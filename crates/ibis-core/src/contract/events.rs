//! Snapshots and subsequent ID-less ibis/changed notifications.
use super::home::HomeJobState;
use super::picker::{DeliveryAck, PickerOpenResult, PickerState};
use super::settings::Preferences;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Subscribe {
    /// Opaque capability from a previous native snapshot. Only completed
    /// delivery statuses survive disconnect, never drafts or live handles.
    pub resume: Option<String>,
    /// Only the desktop application owns the local editor and unattended work.
    #[serde(default)]
    pub desktop: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct ChangeSnapshot {
    pub epoch: u64,
    pub sequence: u64,
    pub session: Option<String>,
    /// Current values through sequence, in publication order.
    pub changes: Vec<Change>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct Change {
    pub epoch: u64,
    pub sequence: u64,
    pub session: Option<String>,
    pub revision: u64,
    pub event: Event,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Event {
    /// Public library state contains no paths, identifiers or document data.
    Library {
        libraries: usize,
        objects: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        sync: Option<SyncHealth>,
    },
    Settings {
        preferences: Preferences,
        pause_ai: bool,
        readable: bool,
    },
    Opened {
        opening: Arc<PickerOpenResult>,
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
    /// Desktop only. Never put library, file or device details on a lock screen.
    SyncAttention {
        needed: bool,
    },
    /// Desktop only: what citations added to a project's `.bib` or could not.
    ProjectAdditions {
        /// Takes back the latest addition.
        undo: Option<super::picker::ProjectAppendUndo>,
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
    Delivery {
        ack: Option<DeliveryAck>,
        outcome: super::write::WriteOutcome,
    },
    Preview {
        job: u64,
        reply: Arc<super::preview::PreviewReply>,
    },
    Peek {
        item: super::ItemRef,
        include_pdf: bool,
        peek: Arc<super::picker::PickerPeek>,
    },
    Suggestion {
        suggestion: Option<super::picker::PickerSuggestion>,
    },
    /// The citation a `rows_first` reply left `preview_pending`, once the
    /// shell has sent nothing for a moment. Draw it as a newer reply.
    Picker {
        state: Arc<PickerState>,
    },
    /// Call changes/subscribe again. Never replay an outstanding write.
    Resync {},
}

/// News about a project's `.bib`. Show each `id` once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectNotice {
    pub id: u64,
    pub text: String,
}

/// The committed folder status. No paths, device identifiers or item data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SyncHealth {
    pub local_saved: usize,
    pub last_folder_write: Option<u64>,
    pub last_peer_acknowledgement: Option<u64>,
    pub waiting_for_peers: usize,
    pub outstanding_files: usize,
    pub conflicts: usize,
    pub not_syncing_since: Option<u64>,
    pub compacted_through: Option<i64>,
    pub problem: Option<SyncProblem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SyncProblem {
    Folder,
    Waiting,
    Format,
    Damaged,
    Fork,
    Limit,
    Rejoin,
    Review,
}
