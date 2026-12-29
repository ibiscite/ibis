//! What a window can do with someone's sources or text, a command can do too. Every window action
//! stands here once, beside the command that does it. What no command does yet is in `ONLY_WINDOWS`,
//! and that list may only shrink.

#![allow(clippy::unwrap_used)]

use ibis_core::contract::home::{HomeLibraryChange, HomeWork};
use ibis_core::contract::picker::PickerActionId;
use ibis_engine::ShellMethod;
use serde_json::Value;
use std::collections::BTreeMap;

/// A command as `docs/cli.md` lists it, and the window actions it does.
const COMMANDS: &[(&str, &str)] = &[
    ("search", "sort-relevance sort-year sort-date-added home/browse"),
    ("show", "peek picker/peek home/record"),
    (
        "preview",
        "quick-look-pdf open-reference open-at-page document:open-reference preview/open",
    ),
    ("find", "preview/find"),
    ("read", "preview/text"),
    ("quote", "preview/act"),
    ("highlights", "preview/highlights"),
    ("page-image", "preview/tile"),
    ("zotero-link", "open-source reveal-in-zotero"),
    (
        "cite",
        "choose-manuscript page keep-order copy copy-entry deliver-bibliography reference-list document:copy-citation \
         document:review-bibliography picker/forms picker/format-preview",
    ),
    ("outputs", "format picker/format-menu"),
    ("lookup", "lookup-online copy-online-result welcome/lookup"),
    ("add", "add-reference add-lookup-bibtex add-lookup-zotero library:save"),
    ("undo", "undo-lookup library:undo"),
    (
        "import-preview",
        "library:drop-files library:read-intake library:look-up-intake library:review-titles",
    ),
    (
        "bib merge",
        "library:save-intake library:read-merge library:toggle-merge library:preview-merge-text library:apply-merge",
    ),
    ("bib fix", "document:offered bib/run"),
    ("project", "picker/project-undo picker/project-decide"),
    (
        "check",
        "retraction-check find-free-copy dead-link-check document:open-document document:check-document \
         document:check-document-local document:recheck-document document:check-document-for-shortcut document:compare-reply check-library document:check-library home/overview",
    ),
    ("verify", "verify-citations check-copied-citation"),
    ("new-works", "document:answered"),
    ("format", "document:finish-document"),
    ("correct-pages", "document:save-corrections"),
    ("reference-set", "document:save-revision"),
    (
        "pack",
        "share-references document:export-document document:export-references document:prepare-share \
         document:share home/save-share",
    ),
    ("archive-link", "archive-link save-archive-link"),
    ("word bibliography", "word-bibliography"),
    ("word refresh", "word-refresh word-restyle"),
    (
        "settings",
        "settings settings/read settings/catalogue settings/detail settings/search settings/file",
    ),
    (
        "settings set",
        "enable-online-lookup settings/change picker/change-format",
    ),
    ("settings import", "settings/import"),
    ("settings export", "settings/export"),
    ("agents", "settings/ai settings/ai-change"),
    ("obsidian", "system/integration"),
    ("repair", "system/maintenance"),
    ("doctor", "diagnostics/report"),
    ("feedback", "app/feedback"),
    ("help", "keyboard-help"),
];

/// What no command does yet.
const ONLY_WINDOWS: &[(&str, &str)] = &[
    (
        "Put a citation into the app in front; in Word, `word insert` does.",
        "deliver picker/deliver",
    ),
    (
        "Leave the current unmatched picker search in the writing app for Word to fill later.",
        "leave-placeholder",
    ),
    ("Cite again what was cited last.", "reopen-last"),
    ("Search for words on the screen.", "search-from-screen"),
    (
        "Choose the library Ibis opens with; a command names its own with `--file`.",
        "locate-library choose-library",
    ),
    ("Give a Zotero reference a citation key.", "save-citation-keys"),
    (
        "Give a PDF to a reference that has none.",
        "library:attach-pdf preview/link",
    ),
    ("Change a key in a manuscript, and undo it.", "document:undo-rename"),
    ("Send a pack to an online service.", "document:upload"),
    // On purpose: a person says yes, not a program.
    (
        "Accept what an AI app wants to add.",
        "review-ai-additions system/reference-change",
    ),
];

/// The window's own business: its size, its draft, what is selected in it, and the asking and
/// answering between it and the engine.
/// `read-page-photo` is a local file chooser and transient selection editor. Its photo and text stay in the window.
/// `picker/pick` is the Google Docs connection asking for the window's picker. `ibis cite` picks by name.
/// `document:ability` runs an ability, and each is a command by itself.
/// `library:merge-details` opens or closes a row. `ibis bib merge` already prints both sides of
/// the proposed changes in its diff, including added entries and their definitions.
const WINDOW: &str = "focus-footer toggle citation-details why-format undo redo start-over row-menu clear-search suggest-clipboard \
    read-page-photo respond-to-notice dismiss-notice open-ibis-window reload cited-since-opening larger-text smaller-text \
    reset-text-size larger-picker keep-open reset-position actions practice allow-paste allow-file-access library \
    document:choose-document document:acknowledge-pack document:acknowledge-share document:library-change document:ability library:merge-details \
    picker/hello changes/subscribe picker/capture-policy picker/place library/open picker/practice-open \
    picker/practice picker/practice-paper welcome/step picker/act picker/format picker/why-format picker/drag picker/delivery-receipt picker/pick write/lookup \
    preview/page preview/outline preview/release preview/go-to preview/select preview/place preview/close \
    preview/cancel preview/keys preview/words settings/licences system/action \
    system/spotlight-change system/shortcuts-change app/updates home/model home/start home/cancel";

/// Every name a contract enum has on the wire.
fn names<T: schemars::JsonSchema>(kind: &str) -> Vec<String> {
    let schema = Value::from(schemars::schema_for!(T));
    let plain = schema["enum"].as_array().into_iter().flatten().cloned();
    let cases = schema["oneOf"].as_array().into_iter().flatten().flat_map(|case| {
        let tagged = case["properties"]["action"]["const"].clone();
        let listed = case["enum"].as_array().cloned().unwrap_or_default();
        listed.into_iter().chain([case["const"].clone(), tagged])
    });
    plain
        .chain(cases)
        .filter_map(|name| Some(format!("{kind}{}", name.as_str()?)))
        .collect()
}

#[test]
fn every_window_action_has_a_command_or_is_written_down() {
    let guide = include_str!("../../../docs/cli.md");
    for (command, _) in COMMANDS {
        let listed = guide.contains(&format!("**`ibis {command}`**"));
        assert!(listed, "docs/cli.md lists no command `ibis {command}`");
    }
    for ability in ibis_engine::abilities::ALL {
        let listed = guide.contains(&format!("**`ibis {}`**", ability.id));
        assert!(listed, "docs/cli.md lists no command `ibis {}`", ability.id);
    }
    let mut left: BTreeMap<String, usize> = BTreeMap::new();
    let written = COMMANDS.iter().chain(ONLY_WINDOWS).map(|(_, actions)| *actions);
    for action in written.chain([WINDOW]).flat_map(str::split_whitespace) {
        *left.entry(action.to_owned()).or_default() += 1;
    }
    let twice: Vec<_> = left.iter().filter(|(_, times)| **times > 1).collect();
    assert!(twice.is_empty(), "Written down twice: {twice:?}");
    let actions = [
        names::<PickerActionId>(""),
        names::<HomeWork>("document:"),
        names::<HomeLibraryChange>("library:"),
        ShellMethod::ALL.map(|method| method.as_str().to_owned()).into(),
    ];
    let missing: Vec<_> = actions
        .concat()
        .into_iter()
        .filter(|action| left.remove(action).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "A window can do this. Give it a command, or say in this file why only the window has it: {missing:?}"
    );
    assert!(left.is_empty(), "Gone from the windows, so take it out here: {left:?}");
}
