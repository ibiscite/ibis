use super::*;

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

    // Settings opens the install page and ends the connection. Only the
    // separate native notice can start one, when the sidebar asks.
    fn setup(&self, request: IntegrationRequest, settings: &Owner) -> Result<IntegrationResult, EngineError> {
        use IntegrationAction::*;
        let language = request.language;
        if matches!(request.action, DisconnectGoogleDocs {}) {
            settings.change(|saved| {
                saved.device.google_docs = None;
                Ok::<_, EngineError>(())
            })?;
        }
        let connected = settings.read().settings.device.google_docs.is_some();
        let (status, mut button) = if connected {
            (
                "settings-google-docs-connected",
                button(language, "ai-apps-disconnect", DisconnectGoogleDocs {}),
            )
        } else {
            (
                "settings-google-docs-off",
                button(language, "settings-google-docs-add", GoogleDocsStatus {}),
            )
        };
        if !connected {
            button.open = Some("https://github.com/ibiscite/ibis/tree/main/plugins/google-docs#install".into());
        }
        Ok(IntegrationResult {
            status: crate::catalogue::say(language, status, &[]),
            button: Some(button),
            ..Default::default()
        })
    }
}
