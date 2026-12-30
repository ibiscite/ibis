//! Menu choices from the current destination.
use super::*;
impl Connection<'_> {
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
            self.text,
            &formats,
            saved,
        )
    }
}
