use super::PickerSession;
use crate::outputs::{self, OutputInfo};
use crate::picker::{actions::owner_name, format_scope::can_remember, output_name};
use crate::{Engine, format};
use ibis_core::contract::picker::*;
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_core::destination::{FormatFrom, FormatKind};

impl PickerSession {
    pub(in crate::picker) fn why_format(
        &mut self,
        engine: &Engine,
        request: PickerWhyFormatRequest,
    ) -> Result<PickerWhyFormat, EngineError> {
        let scope = self.scope.clone().ok_or(ErrorCode::BadInput)?;
        if self.revision != request.revision || !self.opening.ready() {
            return Err(ErrorCode::BadInput.into());
        }
        let base = scope.format.as_deref().and_then(outputs::find);
        let held = self
            .draft
            .held
            .as_deref()
            .or(self.opening.document_format.as_deref())
            .and_then(outputs::find);
        let current = held.as_deref().or(base.as_deref()).ok_or(ErrorCode::BadInput)?;
        let usual = scope.usual_format.as_deref().and_then(outputs::find);
        let lang = self.language;
        let w = |id, args: &[(&str, &str)]| crate::catalogue::say(lang, id, args);
        let name = |output: &OutputInfo| output_name(output, lang);
        let kind = w(
            match scope.kind {
                FormatKind::Documents => "picker-why-documents",
                FormatKind::Keys => "picker-why-keys",
            },
            &[],
        );
        let app = |id: &str| {
            owner_name(
                self.opening.target_app.as_ref().map(|app| app.id.as_str()),
                self.presentation.target_name.as_deref(),
                id,
            )
            .unwrap_or_else(|| w("picker-why-this-app", &[]))
        };
        let remembered = scope
            .remembered_for
            .as_deref()
            .map(app)
            .unwrap_or_else(|| w("picker-why-this-app", &[]));
        let base_name = base
            .as_deref()
            .map(name)
            .unwrap_or_else(|| w("citations-unlisted", &[]));
        let (base_label, mut reason) = match scope.from {
            FormatFrom::Writing => {
                let project = scope.project.as_deref().unwrap_or("");
                (
                    w("picker-native-format-project", &[("name", project)]),
                    w("picker-why-project", &[("project", project), ("format", &base_name)]),
                )
            }
            FormatFrom::App => (
                w("picker-format-remembered", &[("app", &remembered)]),
                w("picker-why-remembered", &[("app", &remembered), ("format", &base_name)]),
            ),
            FormatFrom::Yours => (
                w("picker-why-yours-label", &[("kind", &kind)]),
                w("picker-why-yours", &[("kind", &kind), ("format", &base_name)]),
            ),
            FormatFrom::Suggestion => (
                w("picker-why-suggested-label", &[]),
                w("picker-why-suggestion", &[("kind", &kind), ("format", &base_name)]),
            ),
            FormatFrom::Editor | FormatFrom::GoogleDocs => return Err(ErrorCode::Usage.into()),
        };
        if self.opening.document_format.is_some() && self.draft.held.is_none() {
            reason = w("picker-why-manuscript", &[("format", &name(current))]);
        } else if held.is_some() {
            reason = w("picker-why-held", &[("format", &name(current)), ("reason", &reason)]);
        }

        // Compare the choice being overridden first, then your usual format.
        // Even with no override, offer a distinct example of the same kind.
        let different = |output: &&OutputInfo| output.id != current.id;
        let alternative = if let Some(base) = base.as_deref().filter(different) {
            Some((
                base,
                base_label,
                self.opening.document_format.as_ref().map(|_| base.id.clone()),
            ))
        } else if let Some(usual) = usual.as_deref().filter(different) {
            let label = if scope.usual_suggested {
                w("picker-why-suggested-label", &[])
            } else {
                w("picker-why-yours-label", &[("kind", &kind)])
            };
            Some((usual, label, Some(usual.id.clone())))
        } else {
            outputs::outputs()
                .iter()
                .find(|output| {
                    different(output) && can_remember(output) && format::kind_of(&output.output) == scope.kind
                })
                .map(|output| (output, w("picker-why-alternative", &[]), Some(output.id.clone())))
        };

        let save = |output: &OutputInfo| {
            if scope.project.is_some() || !can_remember(output) {
                return None;
            }
            let expected = scope.clone();
            let format = output.id.clone();
            if scope.remembers_for.is_some() {
                Some(PickerChangeFormatRequest::Remember { expected, format })
            } else if format::kind_of(&output.output) == scope.kind {
                Some(PickerChangeFormatRequest::MakeUsual { expected, format })
            } else {
                None
            }
        };
        let make_default_label = scope.remembers_for.as_deref().map_or_else(
            || w("picker-why-make-default", &[]),
            |id| w("picker-why-make-default-for", &[("app", &app(id))]),
        );
        let mut option = |output: &OutputInfo, label, use_once, make_default| {
            let preview = self.format_preview(
                engine,
                PickerFormatPreviewRequest {
                    id: output.id.clone(),
                    revision: request.revision,
                },
            )?;
            Ok::<_, EngineError>(PickerWhyOption {
                name: name(output),
                label,
                text: preview.citation.map(|citation| citation.text),
                use_once,
                make_default,
            })
        };
        let current_default = (held.is_some() || scope.from == FormatFrom::Suggestion)
            .then(|| save(current))
            .flatten();
        let mut options = vec![option(current, w("picker-why-in-use", &[]), None, current_default)?];
        if let Some((alternative, label, id)) = alternative {
            let make_default = if Some(alternative.id.as_str()) == scope.format.as_deref() {
                None
            } else {
                save(alternative)
            };
            options.push(option(alternative, label, Some(PickerUseOnce { id }), make_default)?);
        }
        Ok(PickerWhyFormat {
            title: w("picker-why-format", &[]),
            reason,
            use_once_label: w("picker-why-use-once", &[]),
            make_default_label,
            options,
        })
    }
}
