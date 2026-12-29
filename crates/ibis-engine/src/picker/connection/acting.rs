//! What a person does in the open picker: choosing, answering a notice, changing the format.

use super::*;

impl<'a> Connection<'a> {
    pub(super) fn read_format(&mut self) -> Result<PickerState, EngineError> {
        if self.session.is_editor() {
            return Ok(self.session.refresh(&self.engine));
        }
        let owner = self.owner();
        let scope = crate::picker::read_format(&owner, self.target.as_ref(), self.site.as_ref())?;
        // Reading back the same settings makes no choice for the manuscript.
        if self.active_document.is_some() && self.session.scope() == Some(&scope) {
            return Ok(self.session.refresh(&self.engine));
        }
        Ok(self.set_scope(scope))
    }

    pub(super) fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, EngineError> {
        if self.session.is_editor() {
            return Err(ErrorCode::Usage.into());
        }
        if let PickerChangeFormatRequest::CitationLocale { locale } = request {
            let owner = self.owner();
            settings::native::change_settings(
                ibis_core::contract::settings::SettingsChangeRequest::SetCitationLocale { locale },
                &owner,
                self.opened().as_ref(),
                |_, _| Err(ErrorCode::BadInput.into()),
            )?;
            let loaded = owner.read();
            let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
            self.session.set_choices(&self.engine, saved.portable.picker_choices());
            return Ok(self.session.refresh(&self.engine));
        }
        let pin = matches!(request, PickerChangeFormatRequest::Pin { .. });
        let chosen = match &request {
            PickerChangeFormatRequest::Remember { format, .. }
            | PickerChangeFormatRequest::MakeUsual { format, .. } => Some(format.clone()),
            _ => None,
        };
        let owner = self.owner();
        let scope = crate::picker::change_format(request, &owner, self.target.as_ref(), self.site.as_ref())?;
        if pin {
            return Ok(self.session.state(&self.engine));
        }
        if let Some(chosen) = chosen {
            self.history().record_format(&chosen);
        }
        Ok(self.set_scope(scope))
    }

    pub(super) fn format_menu(&self, request: PickerFormatMenuRequest) -> Result<PickerFormatMenu, EngineError> {
        let scope = self
            .session
            .format_menu_scope(request.revision)
            .ok_or(ErrorCode::BadInput)?;
        if request.query.len() > 4096 {
            return Err(ErrorCode::BadInput.into());
        }
        let owner = self.owner();
        let loaded = owner.read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        Ok(crate::picker::format_scope::menu(
            self.language,
            &request,
            self.format_choices(saved),
            scope,
            self.session.format().as_deref(),
            saved,
            self.target
                .as_ref()
                .is_some_and(|app| app.system != ibis_core::destination::System::Web),
        ))
    }

    fn set_scope(&mut self, scope: PickerFormatScope) -> PickerState {
        if self.session.app_reference_list().is_some() {
            self.history().enabled(&self.settings);
        }
        if self.active_document.is_some() || self.session.scope() != Some(&scope) {
            self.engine.citations().invalidate(SessionId::PICKER);
        }
        let state = self.session.set_scope(&self.engine, scope);
        self.learn_project();
        self.keep();
        state
    }

    /// Have the project's keys ready before a citation needs them.
    pub(super) fn learn_project(&self) {
        let owner = self.owner();
        let loaded = owner.view();
        if let Some(name) = self.session.scope().and_then(|scope| scope.project.as_deref())
            && let Ok(saved) = loaded.cites()
            && let Ok(writing) = settings::writings::find(saved, name)
            && let Some(path) = &writing.bibliography
        {
            owner.additions.learn(path);
        }
    }

    fn format_choices(&self, saved: &settings::Settings) -> crate::picker::format_scope::PickerFormatChoices {
        let history = self.history();
        let formats = history
            .formats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::picker::format_scope::menu_choices(
            self.language,
            self.target.as_ref(),
            self.site.as_ref(),
            &formats,
            saved,
        )
    }
}
