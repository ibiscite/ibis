//! What a writing app follows from the person's choices in Ibis, so that a
//! plugin needs no defaults of its own.
use super::answers::{Answer, catalogue};
use super::{Cancellation, Engine};
use crate::request::ChoicesRequest;
use ibis_core::contract::OutputSpec;
use ibis_core::destination::AppId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    /// How a citation reads in the app that asks. None when no app was named,
    /// or when a project is chosen for it: citing there also fills the
    /// project's file, which `ibis cite --for-app` does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cites_as: Option<OutputSpec>,
    /// The CSL style for documents.
    pub style: String,
    /// The style's name, as Ibis shows it.
    pub style_name: String,
    /// The citation language, or none for the style's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Whether what was cited may be remembered on this computer.
    pub citation_history: bool,
    /// The open libraries, by the names Ibis shows.
    pub libraries: Vec<String>,
    /// The library a new reference goes to, by name; none when several could take it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adds_to: Option<String>,
}

pub(crate) fn choices(engine: &Engine, request: ChoicesRequest, cancel: &Cancellation) -> Answer<Choices> {
    let loaded = engine.settings_path().map(crate::settings::load);
    let defaults = crate::settings::Settings::default();
    let settings = loaded
        .as_ref()
        .and_then(|loaded| loaded.cites().ok())
        .unwrap_or(&defaults);
    let style = match crate::format::documents(settings).output {
        OutputSpec::Csl { style } => style,
        _ => crate::outputs::DEFAULT_STYLE.into(),
    };
    let cites_as = request.app.and_then(|app| {
        let chosen = crate::format::choose(settings, Some(&AppId::named(&app, crate::SYSTEM)));
        chosen.writing.is_none().then_some(chosen.output)
    });
    let name = |id| engine.picker_library_name(id);
    let libraries = engine.libraries()?.libraries;
    catalogue(
        Choices {
            cites_as,
            style_name: crate::outputs::find(&style).map_or_else(|| style.clone(), |output| output.name.clone()),
            style,
            locale: settings.portable.citation_locale.clone(),
            citation_history: settings.portable.recent_citations(),
            libraries: libraries.iter().filter_map(|info| name(&info.id)).collect(),
            adds_to: engine.default_add_library().as_ref().and_then(name),
        },
        cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_reads_the_style_language_and_history_chosen_in_ibis() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        let engine = Engine::new().unwrap().with_online_settings(settings.clone());
        let ask = || {
            choices(
                &engine,
                ChoicesRequest {
                    app: Some("obsidian".into()),
                },
                &Cancellation::default(),
            )
            .unwrap()
            .data
        };
        let first = ask();
        assert_eq!(
            (
                first.style.as_str(),
                first.locale,
                first.citation_history,
                first.adds_to
            ),
            ("apa", None, true, None)
        );
        std::fs::write(
            &settings,
            r#"{"schema_version":2,"output":"ieee","citation_locale":"de-DE","recent_citations":false}"#,
        )
        .unwrap();
        let file = folder.path().join("thesis.bib");
        std::fs::write(&file, "@book{vale2024, title={Lanterns}}").unwrap();
        engine.open_file(&file, &Cancellation::default()).unwrap();
        assert_eq!(
            ask(),
            Choices {
                cites_as: crate::outputs::find("pandoc").map(|output| output.output.clone()),
                style: "ieee".into(),
                style_name: "IEEE".into(),
                locale: Some("de-DE".into()),
                citation_history: false,
                libraries: vec!["thesis".into()],
                adds_to: Some("thesis".into()),
            }
        );
        // Citing in a project also fills its file, so no format is answered there.
        let app = crate::app_context::app_key(&AppId::named("obsidian", crate::SYSTEM));
        let project = serde_json::json!({
            "schema_version": 2,
            "writings": [{"name": "Atlas", "format": "pandoc"}],
            "writing_apps": {(app): "Atlas"},
        });
        std::fs::write(&settings, project.to_string()).unwrap();
        assert_eq!(ask().cites_as, None);
    }
}
