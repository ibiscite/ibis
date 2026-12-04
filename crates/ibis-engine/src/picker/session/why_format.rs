use super::{PickerSession, word};
use crate::citations::{SessionError, SessionId};
use crate::outputs::{self, OutputInfo};
use crate::picker::{actions::owner_name, format_scope::can_remember, output_name};
use crate::{Cancellation, Engine};
use ibis_core::contract::picker::{
    PickerChangeFormatRequest, PickerWhyFormat, PickerWhyFormatRequest, PickerWhyOption,
};
use ibis_core::destination::{FormatFrom, FormatKind};

impl PickerSession {
    pub(in crate::picker) fn why_format(
        &self,
        engine: &Engine,
        request: PickerWhyFormatRequest,
        cancel: Cancellation,
    ) -> Result<PickerWhyFormat, SessionError> {
        let scope = self
            .scope()
            .filter(|scope| !scope.requires_bibliography)
            .ok_or(SessionError::NotPrepared)?;
        let held = self.held_format().and_then(outputs::find);
        let base = scope.format.as_deref().and_then(outputs::find);
        let current = held.or(base).ok_or(SessionError::NotPrepared)?;
        let usual = scope
            .usual_format
            .as_deref()
            .and_then(outputs::find)
            .ok_or(SessionError::NotPrepared)?;
        let language = self.language();
        let w = |id, args: &[(&str, &str)]| word(language, id, args);
        let name = |output: &OutputInfo| output_name(output, language);
        let kind = w(
            match scope.kind {
                FormatKind::Documents => "picker-why-documents",
                FormatKind::Keys => "picker-why-keys",
            },
            &[],
        );
        let owner_id = if scope.from == FormatFrom::App {
            scope.remembered_for.as_deref()
        } else {
            scope.remembers_for.as_deref()
        };
        let owner = owner_id.and_then(|id| {
            owner_name(
                self.opening.target_app.as_deref(),
                self.presentation.target_name.as_deref(),
                id,
            )
        });
        let app = owner.clone().unwrap_or_else(|| w("picker-why-this-app", &[]));
        let base_name = base.map(name).unwrap_or_default();
        let args = [
            ("app", app.as_str()),
            ("format", base_name.as_str()),
            ("kind", kind.as_str()),
        ];
        let suggested = scope.from != FormatFrom::Writing && scope.usual_suggested;
        let usual_label = w(
            if suggested {
                "picker-why-suggested-label"
            } else {
                "picker-why-yours-label"
            },
            &args,
        );
        let usual_reason = || {
            w(
                if suggested {
                    "picker-why-suggested-usual"
                } else {
                    "picker-why-your-usual"
                },
                &[("format", &name(usual)), ("kind", &kind)],
            )
        };
        let (reason, base_label) = match scope.from {
            FormatFrom::Writing => {
                let project = scope.project.as_deref().ok_or(SessionError::NotPrepared)?;
                let project_args = [("project", project), ("format", base_name.as_str())];
                let sentence = w(
                    if base.is_some() {
                        "picker-why-project"
                    } else {
                        "picker-why-project-unlisted"
                    },
                    &project_args,
                );
                (
                    format!("{sentence} {}", usual_reason()),
                    w("picker-why-project-label", &project_args),
                )
            }
            FormatFrom::App => (
                format!("{} {}", w("picker-why-app", &args), usual_reason()),
                w("picker-why-app-label", &args),
            ),
            FormatFrom::Yours => (w("picker-why-yours", &args), usual_label.clone()),
            FormatFrom::Suggestion => (
                w(
                    if owner.is_some() {
                        "picker-why-suggestion"
                    } else {
                        "picker-why-suggestion-no-owner"
                    },
                    &args,
                ),
                usual_label.clone(),
            ),
        };
        let reason = if let Some(held) = held {
            let sentence = w("picker-why-held", &[("format", &name(held))]);
            format!("{sentence} {reason}")
        } else {
            reason
        };

        let can_change = scope.project.is_none() && scope.remembers_for.is_some();
        let remember = (can_change
            && (held.is_some() || scope.from == FormatFrom::Suggestion)
            && can_remember(current))
        .then(|| PickerChangeFormatRequest::Remember {
            expected: scope.clone(),
            format: current.id.clone(),
        });
        let option = |output: &OutputInfo, label, current, use_once, make_default| -> Result<_, SessionError> {
            let text = engine
                .citations()
                .example(
                    SessionId::PICKER,
                    &request.ticket,
                    &request.content_hash,
                    output.output.clone(),
                    cancel.child(),
                )?
                .run()?;
            Ok(PickerWhyOption {
                format: output.id.clone(),
                name: name(output),
                label,
                text,
                current,
                use_once,
                make_default,
            })
        };
        let mut options = vec![option(current, w("picker-why-in-use", &[]), true, None, remember)?];
        if let Some(base) = base.filter(|base| held.is_some() && base.id != current.id) {
            options.push(option(base, base_label, false, None, None)?);
        } else if held.is_none()
            && matches!(scope.from, FormatFrom::Writing | FormatFrom::App)
            && usual.id != current.id
        {
            let forget = (can_change && scope.remembered_for.is_some() && can_remember(usual)).then(|| {
                PickerChangeFormatRequest::Forget {
                    expected: scope.clone(),
                }
            });
            options.push(option(usual, usual_label, false, Some(usual.id.clone()), forget)?);
        }
        Ok(PickerWhyFormat {
            title: w("picker-why-title", &[]),
            reason,
            use_once_label: w("picker-why-use-once", &[]),
            make_default_label: w("picker-why-make-default", &[]),
            options,
        })
    }
}
