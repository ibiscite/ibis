//! The same shell rows supply the engine's typed dispatch and the link's
//! elapsed time limits. Only the engine expands the parameter and reply types.
use serde::Serialize;

/// A single elapsed-time budget for the request and its reply. A held
/// delivery has a second budget from Held through the receipt reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Deadline {
    Verification,
    Inventory,
    Startup,
    Read,
    Change,
    /// How long a citation may take from Return to the app. It is a paste only
    /// early in that time, and a copy after.
    Delivery,
    /// How long the app may then take to say what it did, while the engine holds
    /// its locks.
    Ack,
    HeldWrite,
    Document,
    Install,
}

impl Deadline {
    pub const fn millis(self) -> u64 {
        match self {
            // A successor can arrive just before a grant, then wait for Word.
            Self::Startup => Self::Delivery.millis() + Self::Ack.millis() + Self::HeldWrite.millis() + 8_000,
            Self::Read => 10_000,
            Self::Verification => 60_000,
            // The background read has separate budgets for attachments and annotations.
            Self::Inventory => 90_000,
            Self::Change => 20_000,
            Self::Delivery => 10_000,
            Self::Ack => ibis_core::destination::PASTE_DEADLINE_MS + 500,
            // One more citation can renumber a whole paper in Word.
            Self::HeldWrite => 3 * 60_000,
            // The formatter itself stops a document that stands still, and each
            // online lookup of a library has its own limit.
            Self::Document => 15 * 60_000,
            Self::Install => 30 * 60_000,
        }
    }

    pub const fn duration(self) -> std::time::Duration {
        std::time::Duration::from_millis(self.millis())
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! with_shell_rows {
    ($rows:ident $($public:tt)*) => {
        $rows! {
            $($public)*
            shell {
                /// The shell's interface language, sent first on each new connection.
                Hello "picker/hello": PickerHelloRequest => PickerHelloResult { turn: Read, deadline: Startup }
                /// Hear what stands now and every later change on this connection.
                ChangesSubscribe "changes/subscribe": Subscribe => Subscribed { turn: Read, deadline: Read }
                /// The paste policy for an app, read before the system captures it.
                CapturePolicy "picker/capture-policy": PickerCapturePolicyRequest => PasteChoice { turn: Read, deadline: Read }
                /// Open the picker for a destination, or open it again after a reconnect.
                Open "library/open": PickerOpenRequest => PickerOpenResult { action: Open, turn: Read, deadline: Startup }
                /// The practice sheet's citations and reference list in one output.
                PracticePaper "picker/practice-paper": PickerPracticePaperRequest => PickerPracticePaper { action: PracticePaper, turn: Read, deadline: Read }
                /// The search field changed. The next scene answers.
                Type "picker/typed": PickerTyped => PickerHeard { turn: Change, deadline: Change }
                /// Something was pressed on a scene. The next scene answers.
                Press "picker/press": PickerPress => PickerHeard { turn: Change, deadline: Change }
                /// What became of a task.
                Done "picker/done": PickerDone => PickerHeard { turn: Change, deadline: Change }
                /// Where the picker opens, without covering the sentence being written.
                Place "picker/place": PickerPlaceRequest => PickerPlace { turn: Read, deadline: Read }
                /// Open a PDF preview, optionally at a printed page.
                PreviewOpen "preview/open": PreviewOpenRequest => PreviewReply { action: PreviewOpen, turn: Change, deadline: Read }
                /// Read one physical page’s dimensions and printed label.
                PreviewPage "preview/page": PreviewPageRequest => PreviewReply { action: PreviewPage, turn: Change, deadline: Read }
                /// Read the document contents.
                PreviewOutline "preview/outline": PreviewDocRequest => PreviewReply { action: PreviewOutline, turn: Change, deadline: Read }
                /// Request a pixel tile and lease its cache entry.
                PreviewTile "preview/tile": PreviewTileRequest => PreviewReply { turn: Change, deadline: Read }
                /// Release a tile after the shell decodes it.
                PreviewRelease "preview/release": PreviewReleaseRequest => PreviewReply { turn: Change, deadline: Read }
                /// Read selectable text and its geometry.
                PreviewText "preview/text": PreviewPageRequest => PreviewReply { action: PreviewText, turn: Change, deadline: Read }
                /// Find matches in the next batch of pages.
                PreviewFind "preview/find": PreviewFindRequest => PreviewReply { action: PreviewFind, turn: Change, deadline: Read }
                /// Find where a printed page number leads.
                PreviewGoTo "preview/go-to": PreviewGoToRequest => PreviewReply { action: PreviewGoTo, turn: Change, deadline: Read }
                /// Select text or a region between two page points.
                PreviewSelect "preview/select": PreviewSelectRequest => PreviewReply { action: PreviewSelect, turn: Change, deadline: Read }
                /// Cite, copy or open the current page or selection.
                PreviewAct "preview/act": PreviewActRequest => PreviewReply { action: PreviewAct, turn: Change, deadline: Read }
                /// Review or confirm the reference for a loose PDF.
                PreviewLink "preview/link": PreviewLinkRequest => PreviewReply { turn: Change, deadline: Read }
                /// Remember the current place or confirm a printed label.
                PreviewPlace "preview/place": PreviewPlaceRequest => PreviewReply { action: PreviewPlace, turn: Change, deadline: Read }
                /// Read what was marked in the open PDF where its reference is kept.
                PreviewHighlights "preview/highlights": PreviewDocRequest => PreviewReply { action: PreviewHighlights, turn: Change, deadline: Read }
                /// Close a preview and cancel its work.
                PreviewClose "preview/close": PreviewDocRequest => PreviewReply { action: PreviewClose, turn: Change, deadline: Read }
                /// Cancel a pending preview job.
                PreviewCancel "preview/cancel": PreviewJobRequest => PreviewReply { turn: Change, deadline: Read }
                /// Read the preview shortcuts for this desktop.
                PreviewKeys "preview/keys": PreviewCatalogueRequest => PreviewReply { turn: Change, deadline: Read }
                /// Read the preview’s catalogue words.
                PreviewWords "preview/words": PreviewCatalogueRequest => PreviewReply { turn: Change, deadline: Read }
                /// Ask the open app's picker for one citation for a Google document.
                Pick "picker/pick": PickerPickRequest => PickerPickResult { turn: Change, deadline: Read }
                /// Reconcile one operation after a lost reply, without repeating it.
                WriteLookup "write/lookup": ibis_core::contract::write::WriteLookup => ibis_core::contract::write::WriteResolution { turn: Read, deadline: Read }
                /// Change a .bib file as a report or the overview offers: shown as one change set, applied when confirmed and undone exactly.
                Bib "bib/run": HomeChange => HomeChangeResult { action: RunBib, turn: Change, deadline: Change }
                /// Undo the latest unchanged append to a saved project's bibliography.
                ProjectUndo "picker/project-undo": ProjectUndoRequest => ProjectUndoResult { action: ProjectUndo, turn: Change, deadline: Change }
                /// Add what a project's bibliography is missing after all.
                ProjectDecide "picker/project-decide": ProjectDecideRequest => ProjectDecideResult { action: ProjectDecide, turn: Change, deadline: Change }
                /// The settings, or the libraries Ibis can find.
                SettingsRead "settings/read": SettingsReadRequest => SettingsResult { action: SettingsRead, turn: Read, deadline: Read }
                /// Change one setting or the library.
                SettingsChange "settings/change": SettingsChangeRequest => SettingsResult { action: SettingsChange, turn: Change, deadline: Change }
                /// Observe local AI app connections and prepare manual setup.
                SettingsAi "settings/ai": SettingsAiRequest => SettingsAiResult { action: SettingsAi, turn: Read, deadline: Read }
                /// Change one AI app connection against the revision shown.
                SettingsAiChange "settings/ai-change": SettingsAiChangeRequest => SettingsAiResult { action: SettingsAiChange, turn: Change, deadline: Change }
                /// References, formatted citations and metadata for desktop system actions.
                SystemAction "system/action": SystemActionRequest => SystemActionResult { action: SystemAction, turn: Read, deadline: Verification }
                /// Apply a reference action the person chose in the desktop shell.
                SystemReferenceChange "system/reference-change": ibis_core::contract::system_actions::SystemReferenceChange => SystemReferenceChanged { action: SystemReferenceChange, turn: Change, deadline: Change }
                /// Grant or revoke local system indexing of a saved library.
                SpotlightChange "system/spotlight-change": SpotlightChangeRequest => SpotlightChangeResult { action: SpotlightChange, turn: Change, deadline: Change }
                /// Let the Mac's Shortcuts use a saved library, or stop them.
                ShortcutsChange "system/shortcuts-change": ShortcutsChangeRequest => ShortcutsChangeResult { action: ShortcutsChange, turn: Change, deadline: Change }
                /// Read or change a writing integration and return its localized controls.
                Integration "system/integration": IntegrationRequest => IntegrationResult { action: Integration, turn: Change, deadline: Install }
                /// Uninstall or repair what Ibis added to other apps: the plan, then that plan carried out.
                Maintenance "system/maintenance": MaintenanceRequest => MaintenanceResult { action: Maintenance, turn: Change, deadline: Install }
                /// Settings rows matching typed words, ranked the same on every system.
                SettingsSearch "settings/search": crate::settings::declaration::SearchRequest => crate::settings::declaration::SearchResult { action: SettingsSearch, turn: Read, deadline: Read }
                /// Draw one Settings detail using the actions and words owned by the engine.
                SettingsDetail "settings/detail": SettingsDetailRequest => crate::settings::detail::SettingsDetailResult { action: SettingsDetail, turn: Read, deadline: Read }
                /// The settings file, made if missing, and a note when Ibis cannot use it.
                SettingsFile "settings/file": SettingsFileRequest => ibis_core::contract::settings::SettingsFile { action: SettingsFile, turn: Read, deadline: Read }
                /// Desktop update policy, checks and verified downloads.
                Updates "app/updates": ibis_core::contract::settings::UpdatesRequest => ibis_core::contract::settings::UpdatesResult { action: Updates, turn: Change, deadline: Install }
                /// Format, locale and local Zotero profile choices for Settings.
                SettingsCatalogue "settings/catalogue": SettingsCatalogueRequest => SettingsCatalogueResult { turn: Read, deadline: Read }
                /// The bundled project licence and individual third-party licences.
                SettingsLicences "settings/licences": SettingsLicencesRequest => SettingsLicencesResult { action: SettingsLicences, turn: Read, deadline: Read }
                /// Advance the introduction without changing any settings.
                WelcomeStep "welcome/step": WelcomeRequest => WelcomeResult { turn: Read, deadline: Read }
                /// Cite a public DOI from Welcome using the person's online setting.
                WelcomeLookup "welcome/lookup": WelcomeLookupRequest => WelcomeLookupResult { action: WelcomeLookup, turn: Read, deadline: Read }
                /// The diagnostics report, with the shell's own facts.
                Diagnostics "diagnostics/report": DiagnosticsRequest => DiagnosticsReport { action: Diagnostics, turn: Read, deadline: Read }
                /// The public page for reporting a problem or suggesting an idea, filled with the version and system.
                Feedback "app/feedback": ibis_core::contract::diagnostics::FeedbackRequest => ibis_core::contract::diagnostics::FeedbackLink { action: Feedback, turn: Read, deadline: Read }
                /// The window's sections, supported files and controls.
                HomeModel "home/model": HomeReadRequest => ibis_core::contract::home::HomeModel { action: HomeModel, turn: Read, deadline: Read }
                /// Describe a new, saved or in-progress Library reference.
                HomeRecord "home/record": ibis_core::contract::home::HomeRecordRequest => ibis_core::contract::home::RecordForm { action: HomeRecord, turn: Read, deadline: Read }
                /// Browse committed local references and resolve the selected item.
                HomeBrowse "home/browse": ibis_core::contract::home::HomeBrowseRequest => ibis_core::contract::home::HomeLibraryView { action: HomeBrowse, turn: Read, deadline: Read }
                /// The Library page the window starts on with no document.
                HomeOverview "home/overview": ibis_core::contract::home::HomeOverviewRequest => ibis_core::contract::home::HomeLibraryOverview { action: HomeOverview, turn: Read, deadline: Read }

                /// Recheck a staged handoff, including a document's attachments, and save a file if asked.
                HomeSaveShare "home/save-share": ibis_core::contract::home::HomeSaveShareRequest => ibis_core::contract::home::HomeSaveShareResult { action: HomeSaveShare, turn: Change, deadline: Document }
                /// Start a window job on this connection.
                HomeStart "home/start": HomeStartRequest => HomeJobState { action: HomeStart, turn: Change, deadline: Change }
                /// Cancel a window job on the connection that started it.
                HomeCancel "home/cancel": HomeJobRequest => HomeJobState { turn: Change, deadline: Change }
            }
        }
    };
}

macro_rules! limits {
    (shell {$(
        $(#[doc = $doc:literal])+
        $method:ident $name:literal: $params:ty => $reply:ty {
            $(action: $action:ident,)? turn: $turn:ident, deadline: $deadline:ident
        }
    )*}) => {
        pub(crate) fn for_method(name: &str) -> Option<Deadline> {
            match name {
                $($name => Some(Deadline::$deadline),)*
                _ => None
            }
        }
    };
}
with_shell_rows!(limits);
