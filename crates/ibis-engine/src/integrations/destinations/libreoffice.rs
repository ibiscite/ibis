use super::*;

pub(super) struct Module;

impl Destination for Module {
    fn id(&self) -> &'static str {
        ID
    }

    fn row(&self) -> Row {
        integration_row(
            WritingApp::LibreOffice,
            RowId::ConnectionLibreOffice,
            "settings-libreoffice",
            "settings-libreoffice-line",
            "settings-libreoffice-help",
            &["settings-libreoffice-words"],
        )
    }

    fn setup(&self, request: IntegrationRequest, _: &Owner) -> Result<IntegrationResult, EngineError> {
        use IntegrationAction::*;
        let language = request.language;
        let text = |id| crate::catalogue::say(language, id, &[]);
        use crate::libreoffice::{self, State};
        let mut state = libreoffice::status().state;
        let mut problem = None;
        if matches!(request.action, AddToLibreOffice {}) && matches!(state, State::Needed | State::Outdated) {
            if libreoffice::setup().is_err() {
                problem = Some(text("libreoffice-addon-failed"));
            }
            // Opening the extension only starts LibreOffice's consent flow.
            state = libreoffice::status().state;
        }
        let (status, label) = match state {
            State::NoLibreOffice => ("settings-libreoffice-missing", None),
            State::NeedsPython => (libreoffice::NEEDS_PYTHON_MESSAGE, None),
            State::Ready => ("settings-libreoffice-ready", None),
            State::Needed => ("settings-libreoffice-needed", Some("settings-libreoffice-add")),
            State::Outdated => ("settings-libreoffice-outdated", Some("settings-libreoffice-update")),
        };
        Ok(IntegrationResult {
            status: text(status),
            problem,
            button: label.map(|label| button(language, label, AddToLibreOffice {})),
            ..Default::default()
        })
    }
}
