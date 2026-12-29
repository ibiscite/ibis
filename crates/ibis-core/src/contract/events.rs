//! What a connection hears without asking, as ID-less `ibis/changed`
//! notifications after `changes/subscribe`: first what stands now, then each
//! change, in order.
use super::home::HomeJobState;
use super::picker::{PickerOpenResult, PickerState};
use super::picking::{PickerScene, PickerTaskNews};
use super::settings::Preferences;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Subscribe {
    /// Only the desktop application owns the local editor and unattended work.
    #[serde(default)]
    pub desktop: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Subscribed {}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Event {
    Settings {
        preferences: Preferences,
        pause_ai: bool,
        readable: bool,
    },
    Opened {
        opening: Arc<PickerOpenResult>,
    },
    /// Live desktop only. Discard on disconnect and never keep in recents.
    QuoteOffer {
        offer: Option<String>,
        label: String,
    },
    Editor {
        request: Option<String>,
    },
    AiAdditions {
        state: Arc<super::system_actions::AiAdditionState>,
    },
    Update {
        result: Arc<super::settings::UpdatesResult>,
    },
    /// Desktop only: what citations added to a project's `.bib` or could not.
    ProjectAdditions {
        /// Takes back the latest addition.
        undo: Option<super::home::UndoOffer>,
        /// Cited, but not in the project's `.bib`. Each stays until it is
        /// solved or dismissed.
        open: Vec<super::picker::ProjectOpenReference>,
        notice: Option<ProjectNotice>,
    },
    WordSuggestion {
        opening: u64,
    },
    Job {
        job: Arc<HomeJobState>,
    },
    /// The document behind the report on screen, or a bibliography it was
    /// checked against, was saved again. If that report is still shown, send
    /// `check-document-local` for this path. It asks nothing online.
    Document {
        path: String,
    },
    Preview {
        job: u64,
        reply: Arc<super::preview::PreviewReply>,
    },
    Peek {
        /// The picker state that was asked about.
        revision: u64,
        item: super::ItemRef,
        include_pdf: bool,
        peek: Arc<super::picker::PickerPeek>,
    },
    Suggestion {
        /// The picker state it belongs to.
        revision: u64,
        suggestion: Option<super::picker::PickerSuggestion>,
    },
    /// The citation a `rows_first` reply left `preview_pending`, once the
    /// shell has sent nothing for a moment. Draw it as a newer reply.
    Picker {
        state: Arc<PickerState>,
    },
    /// The picker as it is now. Draw it in place of the one before.
    Scene {
        scene: Arc<PickerScene>,
    },
    /// Do this once and answer with `picker/done`. None is ever skipped.
    Task {
        task: Arc<PickerTaskNews>,
    },
}

/// News about a project's `.bib`. Show each `id` once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectNotice {
    pub id: u64,
    pub text: String,
}
