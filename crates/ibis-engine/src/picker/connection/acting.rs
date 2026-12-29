//! Menu choices from the current destination.
use super::*;
impl Connection<'_> {
    pub(super) fn learn_project(&self) {
        let owner = self.owner();
        let loaded = owner.view();
        if let Some(name) = self
            .runner
            .as_ref()
            .map(|r| &r.scope)
            .and_then(|scope| scope.project.as_deref())
            && let Ok(saved) = loaded.cites()
            && let Ok(writing) = settings::writings::find(saved, name)
            && let Some(path) = &writing.bibliography
        {
            owner.additions.learn(path);
        }
    }

    pub(super) fn format_choices(
        &self,
        saved: &settings::Settings,
    ) -> crate::picker::format_scope::PickerFormatChoices {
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
