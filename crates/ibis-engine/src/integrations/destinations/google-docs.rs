use super::*;
use crate::google_docs::GoogleDocs;

pub(super) struct Module;

impl Destination for Module {
    fn id(&self) -> &'static str {
        ID
    }

    fn row(&self) -> Row {
        integration_row(
            WritingApp::GoogleDocs,
            RowId::ConnectionGoogleDocs,
            "settings-google-docs",
            "settings-google-docs-line",
            "settings-google-docs-line",
            &[],
        )
    }

    // Settings lets the sidebar ask, opens the install page, and ends the
    // connection. Only the separate native notice can allow one.
    fn setup(&self, request: IntegrationRequest, settings: &Owner) -> Result<IntegrationResult, EngineError> {
        use IntegrationAction::*;
        let language = request.language;
        let change = match request.action {
            DisconnectGoogleDocs {} => Some(None),
            TurnOnGoogleDocs {} if settings.read().settings.device.google_docs.is_none() => {
                Some(Some(GoogleDocs::default()))
            }
            _ => None,
        };
        if let Some(docs) = change {
            settings.change(|saved| {
                saved.device.google_docs = docs;
                Ok::<_, EngineError>(())
            })?;
        }
        let docs = settings.read().settings.device.google_docs.clone();
        let (status, button) = match &docs {
            Some(docs) if docs.connected() => (
                "settings-google-docs-connected",
                button(language, "ai-apps-disconnect", DisconnectGoogleDocs {}),
            ),
            // The listener serves the page, so it has to run first.
            Some(_) => {
                let mut add = button(language, "settings-google-docs-add", GoogleDocsStatus {});
                add.open = Some(crate::google_docs::INSTALL.into());
                ("settings-google-docs-ready", add)
            }
            None => (
                "settings-google-docs-off",
                button(language, "settings-google-docs-turn-on", TurnOnGoogleDocs {}),
            ),
        };
        Ok(IntegrationResult {
            status: crate::catalogue::say(language, status, &[]),
            button: Some(button),
            docs_server: docs.is_some(),
            ..Default::default()
        })
    }
}
