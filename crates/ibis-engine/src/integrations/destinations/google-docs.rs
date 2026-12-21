use super::*;
use crate::settings::declaration::{Action, Binding, action};

pub(super) struct Module;

impl Destination for Module {
    fn id(&self) -> &'static str {
        ID
    }

    fn row(&self) -> Row {
        Row {
            binding: Binding::OpenLink {
                url: "https://github.com/ibiscite/ibis/tree/main/plugins/google-docs#install",
            },
            ..action(
                RowId::ConnectionGoogleDocs,
                "settings-google-docs",
                "settings-google-docs-line",
                "settings-google-docs-add",
                Action::OpenPage,
            )
        }
    }

    // The install link opens the host. Only the separate native prompt
    // can answer an incoming request from the sidebar.
    fn setup(&self, _: IntegrationRequest) -> Result<IntegrationResult, EngineError> {
        Err(ErrorCode::BadInput.into())
    }
}
