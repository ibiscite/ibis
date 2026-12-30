//! What the picker's session and its window say to each other.
//!
//! The window sends what was typed ([`PickerTyped`]) and what was pressed
//! ([`PickerPress`]), in order and without waiting. The engine sends the whole
//! screen as `scene` news ([`PickerScene`]) and asks for what only the system can
//! do as `task` news ([`PickerTask`]), answered once with [`PickerDone`].
//!
//! The window keeps its text field, the focus and the scene drawn last. It decides
//! nothing about the citation: rows, buttons and keys come from the scene.
use super::ItemRef;
use super::citation::{CitationForm, DisplayTree, LocatorTerm};
use super::picker::{
    DeliveryAction, DeliveryEffect, DeliveryId, PickerAddPage, PickerAnnouncement, PickerDetails, PickerKeyChord,
    PickerOver, PickerPeek, PickerReaderPage, PickerSection, PickerWordCitation, WordInsertion,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerChoose {
    One,
    Many,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickedWork {
    pub item: ItemRef,
    pub cite: super::Fingerprint,
}

/// The text of the search field after a change. Send one for each change, but not
/// while an input method still composes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerTyped {
    /// The `revision` that `library/open` answered.
    pub opening: u64,
    /// One more than for the typing before, from 1 in each opening.
    pub number: u64,
    pub text: String,
}

/// Something pressed, and the scene it was pressed on: the one drawn last by then.
/// A key held down sends nothing more unless its button `repeats`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPress {
    pub opening: u64,
    pub scene: u64,
    /// Opaque native change count at key-down. No clipboard contents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard_guard: Option<u64>,
    pub what: PickerTouch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "touch", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerTouch {
    /// A button of the scene, by its key, a click or a menu.
    Button {
        id: String,
        /// The row or reference whose menu or own button it was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<PickerSpot>,
    },
    /// An arrow in the list. Page keys send more steps.
    Move {
        steps: i32,
    },
    /// A row was clicked once.
    Row {
        row: usize,
    },
    /// Backspace in an empty search field.
    Backspace {},
    /// Fields of one reference, after each change.
    Details {
        reference: usize,
        control: super::picker::PickerDetailControl,
        locator_kind: LocatorTerm,
        details: PickerDetails,
    },
    /// Cancel a waiting key without sending unfinished text.
    Composing {},
    /// Opening facts can arrive after the first scene.
    Selected {
        text: String,
    },
    Cursor {
        before: String,
        after: String,
    },
    CitationHere {
        citation: String,
    },
    /// Review a match on the marked work. The engine verifies the attachment
    /// and the words and supplies the printed label. This never sends.
    Passage {
        /// The work whose PDF the pane displayed, before the review press.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cite: Option<super::Fingerprint>,
        attachment: String,
        pdf_page: u32,
        words: String,
        quoting: bool,
    },
    Browser {
        url: String,
    },
    ZoteroRows {
        titles: Vec<String>,
    },
    Manager {
        zotero: super::settings::ZoteroPresence,
        previous: bool,
    },
    Shown {
        say: u64,
    },
    /// While a receipt is hovered or contains keyboard focus.
    PauseNotice {
        say: u64,
        paused: bool,
    },
    Used {
        button: Option<String>,
        mouse: bool,
    },
    Drag {
        row: Option<usize>,
        provider: String,
    },
    /// Only the file handle, never a drag of the row itself.
    DragFile {
        row: usize,
        provider: String,
    },
    /// Search inside a menu without replacing the search field.
    Filter {
        text: String,
    },
    Mark {
        id: String,
    },
    /// The style read from this pane's own document, including an unsaved one.
    DocumentStyle {
        id: String,
    },
    /// The same captured destination regained or lost paste capability.
    Front {
        paste_ready: bool,
        copy: Option<crate::destination::CopyReason>,
    },
    /// A reference was dragged this many places in the citation.
    Reorder {
        reference: usize,
        steps: i32,
    },
    /// The page shown in the reader, to cite it.
    Page {
        page: PickerReaderPage,
    },
    /// A file or text was dropped on the window.
    Drop {
        what: PickerDropped,
    },
    /// Another window has the focus now.
    Leave {},
}

/// Counted on the pressed scene, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "at", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerSpot {
    /// Of all rows, over every section.
    Row {
        row: usize,
    },
    Reference {
        reference: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerDropped {
    File { path: String },
    Text { text: String },
}

/// Typing and presses are answered by the next scene.
#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerHeard {
    /// The pane waits for at least this drawing on its separate change stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<u64>,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerPaneState {
    /// A held press or a delivery still awaiting its receipt.
    Pending,
    /// The marked paper and its passage have been checked together.
    Passage,
}

/// Everything the picker shows. Each scene replaces the one before; one with a lower
/// number than the drawn one is late and is dropped.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerScene {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PickerPaneState>,
    pub opening: u64,
    pub number: u64,
    pub field: PickerFieldText,
    /// The list. It may still belong to an earlier search while `searching`.
    pub sections: Vec<PickerSection>,
    /// The marked row, counted over every section.
    pub marked: Option<usize>,
    /// One for each row that has a menu, by its place.
    pub row_menus: Vec<PickerRowMenuPlace>,
    /// "24 references".
    pub count: Option<String>,
    pub searching: bool,
    /// In place of an empty list.
    pub empty: Option<PickerNothing>,
    /// A line beside the first heading.
    pub hint: Option<String>,
    /// The filters read out of the search, each with a button that takes it out.
    pub filters: Vec<PickerChip>,
    /// What the app in front points at, above the list.
    pub clue: Option<PickerClue>,
    /// The citation being made. Absent while there is none.
    pub citation: Option<PickerCitationLine>,
    /// The name of the format, for its button.
    pub format: String,
    pub format_button: Option<String>,
    pub search_tools: Vec<String>,
    /// What was done or went wrong, the most important first. Show the first; the
    /// others wait.
    pub says: Vec<PickerSay>,
    /// Lies over the list. The field then belongs to it.
    pub panel: Option<PickerPanel>,
    /// Peek sits beside the results. It never takes the field or outlives the picker.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peek: Option<PickerPeekPanel>,
    /// Every button there is, also those only a key presses. All other places name
    /// one by its `id`, and a key pressed anywhere in the window is looked up here.
    pub buttons: Vec<PickerButton>,
    /// The shortcuts that work on this screen, grouped for keyboard help.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shortcuts: Vec<PickerShortcutGroup>,
    /// The one accented button, at the end of the footer.
    pub main: Option<String>,
    /// The other buttons of the footer, in order.
    pub footer: Vec<String>,
    /// Stay visible while another window has the focus.
    pub stays: bool,
    pub size: super::settings::PickerSize,
    pub text_size: super::settings::TextSize,
    pub library: Option<String>,
    pub tour_step: Option<String>,
    /// For a screen reader. Speak it once.
    pub announcement: Option<PickerAnnouncement>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerShortcutGroup {
    pub title: String,
    pub items: Vec<PickerShortcut>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerShortcut {
    pub label: String,
    /// Display only. A range like 1–9 stands for several numbered buttons.
    pub keys: Vec<PickerKeyChord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerFieldText {
    pub prompt: String,
    /// The number of the last typing the engine has.
    pub typed: u64,
    /// Put this in the field. It stays in later scenes, so do it once for each `id`,
    /// and only while `after` is the number of the last typing the window sent: a
    /// person who typed on is never overwritten. It is no typing of its own.
    pub set: Option<PickerSetText>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerSetText {
    pub id: u64,
    pub after: u64,
    pub text: String,
    /// Select it all, so that the next key replaces it.
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerButton {
    pub id: String,
    pub label: String,
    /// For a narrow place.
    pub short: Option<String>,
    /// The name of its picture, the same on every system.
    pub symbol: Option<String>,
    /// For the hint and the screen reader.
    pub description: Option<String>,
    /// The one to show first.
    pub keys: Vec<PickerKeyChord>,
    pub checked: Option<bool>,
    /// Why it can't be pressed now. Pressing it anyway says so.
    pub off: Option<String>,
    /// A key held down presses it again and again.
    pub repeats: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerButtonGroup {
    pub label: Option<String>,
    pub buttons: Vec<String>,
}

/// One menu and every row it belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerRowMenuPlace {
    pub rows: Vec<usize>,
    /// Inline controls, double click and modifier click, all with a Row spot.
    pub inline: Vec<String>,
    pub activate: Option<String>,
    /// Label of a separate PDF drag handle when available.
    pub drag_file: Option<String>,
    pub toggle: Option<String>,
    pub groups: Vec<PickerButtonGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerNothing {
    pub title: String,
    pub detail: Option<String>,
    /// The first is the accented one.
    pub buttons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerChip {
    pub label: String,
    pub button: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerClue {
    pub title: String,
    pub detail: String,
    /// The first is the accented one.
    pub buttons: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerCitationLine {
    /// In order, those on the shelf before those only typed.
    pub references: Vec<PickerReference>,
    /// How it reads. While `writing` it is the one before.
    pub text: Option<String>,
    pub display: Option<DisplayTree>,
    pub writing: bool,
    /// The place in `display` to press for a page, drawn in its stead.
    pub add_page: Option<PickerAddPage>,
    /// The citation in the document that this one replaces: "(Vale, 2021) becomes".
    pub replaces: Option<String>,
    /// What the document won't get, such as a page the style leaves out.
    pub left_out: Option<String>,
    /// The words for more than one reference: "3 references".
    pub count: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerReference {
    /// The same for as long as it is in the citation, for the focus and movement.
    pub id: String,
    pub item: ItemRef,
    pub label: String,
    /// "p. 41".
    pub note: Option<String>,
    /// It is on the shelf, and not only typed.
    pub added: bool,
    /// Why it can't be cited as it stands, such as a record that changed.
    pub problem: Option<String>,
    pub details: PickerDetails,
    pub locator_kind: LocatorTerm,
    /// The buttons of its menu.
    pub menu: Vec<PickerButtonGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PickerSay {
    /// Title-free wording permitted outside a hidden picker.
    pub outside: Option<String>,
    /// The same for as long as it is the same message.
    pub id: u64,
    pub text: String,
    pub kind: PickerSayKind,
    /// The first is what helps.
    pub buttons: Vec<String>,
    /// The button that takes the message away, if one does.
    pub close: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerSayKind {
    Problem,
    Done,
    Offer,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPeekPanel {
    pub item: ItemRef,
    pub paper: Box<PickerPeek>,
    pub buttons: Vec<String>,
    pub close: String,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "panel", rename_all = "kebab-case")]
pub enum PickerPanel {
    /// Commands, formats or files to choose from. Typing filters them, arrows move.
    Menu {
        /// The exact filter for these results. Only activate them while the field still agrees.
        filter: String,
        title: String,
        /// The paper it acts on.
        about: Option<String>,
        groups: Vec<PickerButtonGroup>,
        /// The marked button.
        marked: Option<String>,
        preview: Option<Box<super::picker::PickerFormatPreviewResult>>,
    },
    /// The fields of one reference of the citation.
    Details {
        reference: usize,
        forms: Vec<CitationForm>,
        locators: Vec<super::picker::PickerLocator>,
        tab_order: Vec<super::picker::PickerDetailControl>,
        examples: Option<super::draft::FormDetails>,
        close: String,
    },
    /// A question before something is saved or leaves the computer.
    Ask {
        title: String,
        /// Paragraphs.
        text: Vec<String>,
        /// Word for word what would be sent.
        sends: Option<String>,
        changes: Option<super::change::ChangeSet>,
        /// The first is the accented one.
        buttons: Vec<String>,
    },
}

/// One locally readable PDF. Native Quick Look uses the URL, Ibis readers
/// select the same file by its attachment identity.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerPdf {
    pub uri: String,
    pub attachment: super::Fingerprint,
}

/// Something only the window or its system can do. Do it once, in order, and answer
/// with the same `id`.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerTaskNews {
    pub opening: u64,
    pub id: DeliveryId,
    /// Echo from the initiating press. Compare before any clipboard write.
    /// On mismatch do nothing and report Stopped. Guard paste and restoration
    /// separately with the change count returned by your own write.
    pub clipboard_guard: Option<u64>,
    pub task: PickerTask,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "task", rename_all = "kebab-case")]
pub enum PickerTask {
    EnableLogin {},
    /// Only this staged version may restart and only this local report may be copied.
    RestartUpdate {
        version: String,
    },
    CopyCrashReport {
        written: u64,
    },
    Chosen {
        works: Vec<PickedWork>,
    },
    /// Open the Home share sheet for exactly these staged references. Send nothing.
    Share {
        works: Vec<PickedWork>,
    },
    Drag {
        provider: String,
        content: super::picker::PickerDragResult,
    },
    Reload {},
    Restart {},
    ResetPosition {},
    Capture {
        source: PickerCapture,
    },
    Home {
        page: String,
    },
    ChooseLibrary {},
    /// Ask for the moved library file, starting in its former folder.
    LocateLibrary {},
    CheckDocument {},
    /// A command for the Word document the picker opened over.
    Word {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change: Option<super::Fingerprint>,
        command: super::picker::PickerActionId,
        format: Option<String>,
    },
    Help {},
    /// From sample practice, take Welcome to its Library step.
    UseOwnLibrary {},
    PracticeComplete {
        citation: String,
        items: Vec<super::CitationItem>,
    },
    Deliver {
        delivery: Box<PickerHandOver>,
    },
    /// Writer takes the citation itself. Put the picker away and give Writer the
    /// keyboard, then say so: what is typed from now on is for the document.
    Away {},
    /// Writer took nothing, or the picker stays open. Show it as it was.
    Back {},
    /// Something other than the citation goes on the clipboard.
    Copy {
        text: String,
        html: Option<String>,
        rtf: Option<String>,
    },
    /// A page or file in the app the system has for it, a PDF at `page` where it can.
    Open {
        uri: String,
        page: Option<std::num::NonZeroU32>,
    },
    /// The file selected in the file manager.
    Reveal {
        uri: String,
    },
    QuickLook {
        title: String,
        item: ItemRef,
        files: Vec<PickerPdf>,
    },
    CopyFile {
        uri: String,
    },
    ShareFile {
        uri: String,
    },
    /// The PDF in Ibis's own reader.
    Read {
        item: ItemRef,
        attachment: Option<super::Fingerprint>,
        printed: Option<String>,
        words: Option<String>,
    },
    ChooseFile {
        title: String,
        extensions: Vec<String>,
    },
    SaveFile {
        replace: bool,
        title: String,
        name: String,
    },
    Settings {
        page: Option<String>,
    },
    /// The system's own steps for a permission it withholds.
    Permission {
        permission: PickerPermission,
    },
    /// Hide the window. The citation stays with the engine.
    Close {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerCapture {
    Clipboard,
    ClipboardMatch,
    Selection,
    Screen,
    Photo,
    /// Only after choosing to read an image on the clipboard.
    Screenshot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerPermission {
    Paste,
    ScreenRecording,
    Automation,
    Files,
}

/// The citation to put in the document. In a pane, SendToEditor means insert
/// into that document using the live field if present, otherwise the text.
/// A paste closes the window first, unless it
/// stays; where the paste can't be done any more, copy the text and say why.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerHandOver {
    /// Reviewed quotation immediately before the citation.
    pub before: Option<String>,
    pub action: DeliveryAction,
    pub text: String,
    pub html: Option<String>,
    pub rtf: Option<String>,
    /// Put back what the clipboard held once the paste has landed.
    pub give_back: bool,
    /// Bring the window back afterwards, without the keyboard.
    pub reopen: bool,
    /// For Word: the live citation, written with `ibis word insert`.
    pub word: Option<PickerWordCitation>,
    /// The text in the document that the paste replaces.
    pub over: Option<PickerOver>,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDone {
    pub id: DeliveryId,
    pub outcome: PickerOutcome,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerOutcome {
    /// After `deliver`.
    Delivered {
        effect: DeliveryEffect,
        /// What `ibis word insert` answered, unread.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        word: Option<WordInsertion>,
    },
    /// Text supplied by the requested capture.
    Text {
        text: String,
    },
    /// After a file dialog. None when it was cancelled.
    Chosen {
        path: Option<String>,
    },
    Done {},
    Failed {},
    /// The requested OCR tool or language is missing.
    NoReader {},
}
