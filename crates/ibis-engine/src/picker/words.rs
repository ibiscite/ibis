//! Swift renders these short, catalogue-owned labels before the daemon opens.
use ibis_core::contract::Language;
use std::collections::BTreeMap;

/// Where a shell puts its value into a word, and its second value.
const VALUE: &str = "{IBIS_VALUE}";
const VALUE_2: &str = "{IBIS_VALUE_2}";

pub fn shell_words(language: Language) -> BTreeMap<&'static str, String> {
    let fixed = [
        ("app", "picker-native-app"),
        ("accessDrag", "picker-native-access-drag"),
        ("about", "settings-about"),
        ("copyVersion", "about-copy-version"),
        ("versionCopied", "about-version-copied"),
        ("versionCopyFailed", "app-tray-version-copy-failed"),
        ("settings", "app-tray-settings"),
        ("checkForUpdates", "app-tray-update"),
        ("settingsSaveFailed", "settings-choice-failed"),
        ("settingsReadFailed", "picker-native-settings-read-failed"),
        ("settingsReplaceLibrary", "picker-native-settings-replace-library"),
        ("settingsPasteReady", "picker-native-settings-paste-ready"),
        (
            "settingsPasteAccessNeeded",
            "picker-native-settings-paste-access-needed",
        ),
        ("loginItemRemove", "picker-native-login-item-remove"),
        ("noLibrarySelected", "library-none-chosen"),
        ("pasteTryAgain", "picker-native-paste-step-return"),
        ("deliveryPasteSent", "picker-delivery-paste-sent-generic"),
        ("deliveryAppConfirmedGeneric", "picker-delivery-app-confirmed-generic"),
        (
            "deliveryAppUnconfirmedGeneric",
            "picker-delivery-app-unconfirmed-generic",
        ),
        ("deliverySentCopyFailed", "picker-delivery-sent-copy-failed"),
        (
            "deliveryAppUnconfirmedCopyFailed",
            "picker-delivery-app-unconfirmed-copy-failed",
        ),
        ("deliveryClipboardChanged", "picker-delivery-clipboard-changed"),
        ("deliveryPriorPaste", "picker-delivery-prior-paste"),
        ("deliveryCtrlHeld", "picker-delivery-ctrl-held"),
        ("deliveryVHeld", "picker-delivery-v-held"),
        ("deliveryCtrlAndVHeld", "picker-delivery-ctrl-and-v-held"),
        ("deliveryPartialInput", "picker-delivery-partial-input"),
        ("wordInserted", "picker-word-inserted"),
        ("wordInsertFailed", "picker-word-insert-failed"),
        ("wordFieldUnconfirmed", "picker-word-field-unconfirmed"),
        ("copyMode", "picker-native-paste-copy-mode"),
        ("openSystemSettings", "general-paste-open"),
        ("tryAgain", "app-tray-retry"),
        ("windowMenu", "picker-native-window-menu"),
        ("closeWindow", "picker-native-close-window"),
        ("helpMenu", "picker-native-help-menu"),
        ("editMenu", "picker-native-edit-menu"),
        ("editRedo", "picker-native-redo"),
        ("editCut", "picker-native-cut"),
        ("editCopy", "picker-native-copy"),
        ("editPaste", "picker-native-paste"),
        ("editSelectAll", "picker-native-select-all"),
        ("copyDiagnostics", "picker-native-copy-diagnostics"),
        ("diagnosticsCopied", "picker-native-diagnostics-copied"),
        ("panel", "picker-native-panel"),
        ("open", "picker-native-open"),
        ("shortcut", "keys-shortcut"),
        ("commands", "picker-commands"),
        ("citationLabel", "picker-peek-citation"),
        ("peekKey", "picker-peek-key"),
        ("tipTitle", "picker-tip-card-title"),
        ("copied", "picker-copied"),
        ("useOwnLibrary", "picker-use-own-library"),
        ("resetPosition", "picker-native-reset-position"),
        ("shortcuts", "settings-shortcuts"),
        ("recordShortcut", "shortcuts-record"),
        ("restoreShortcut", "shortcuts-use-default"),
        ("shortcutNotAssigned", "shortcuts-not-assigned"),
        ("shortcutInvalid", "shortcuts-refusal-invalid"),
        ("shortcutNeedsModifier", "picker-native-shortcut-needs-modifier"),
        ("shortcutAltGr", "shortcuts-refusal-alt-gr"),
        ("shortcutReserved", "shortcuts-refusal-app-shortcut"),
        ("shortcutInUse", "shortcuts-refusal-in-use"),
        ("shortcutNotSaved", "picker-native-shortcut-not-saved"),
        ("shortcutCardChange", "onboarding-card-change"),
        ("shortcutCardClose", "onboarding-card-close"),
        ("shortcutCardLine", "onboarding-card-line"),
        ("resetConfirm", "settings-reset-all-confirm"),
        ("resetConfirmLine", "settings-reset-all-confirm-line"),
        ("resetConfirmButton", "settings-reset-all-confirm-button"),
        ("quit", "picker-native-quit"),
        ("allowPaste", "picker-native-allow-paste"),
        ("openLibrary", "picker-native-open-library"),
        ("openIbisWindow", "home-open"),
        ("verifyCitations", "verify-command"),
        ("verifyFix", "verify-fix"),
        ("verifyAdd", "verify-add"),
        ("verifyCopied", "verify-copied"),
        ("aiAdded", "ai-add-review"),
        ("aiKeep", "ai-add-keep"),
        ("aiRemove", "ai-add-remove"),
        ("aiKeepAll", "ai-add-keep-all"),
        ("aiReviewPrevious", "ai-add-review-previous"),
        ("aiReviewNext", "ai-add-review-next"),
        ("aiConfirmAdd", "ai-add-confirm-yes"),
        ("aiDontAdd", "ai-add-confirm-no"),
        ("aiAuthorizeZotero", "ai-add-zotero-authorize"),
        ("homeChooseDocument", "home-choose-document"),
        ("missingShortcut", "picker-native-shortcut-unavailable"),
        ("search", "picker-search-label"),
        ("startOver", "picker-native-start-over"),
        ("chosenReferences", "picker-chosen-references"),
        ("recentPickerCitations", "picker-tray-recent-citations"),
        ("commandPalette", "picker-command-palette"),
        ("commandPaletteHelp", "picker-command-palette-help"),
        ("searchReferences", "intent-search-references"),
        ("openReference", "home-open-reference"),
        ("spotlightLibrary", "picker-spotlight-library"),
        ("spotlightExplanation", "picker-spotlight-explanation"),
        ("searchFormats", "palette-search-formats"),
        ("noFormats", "palette-no-formats"),
        ("pinFormat", "picker-format-pin"),
        ("unpinFormat", "picker-format-unpin"),
        ("sortResults", "picker-sort"),
        ("copyInstead", "picker-copy-instead"),
        ("copyEntry", "picker-copy-entry"),
        ("format", "picker-native-format"),
        ("formatOptions", "picker-format-options"),
        ("formatPreview", "picker-native-format-preview"),
        ("formatPreviewUnavailable", "picker-native-format-preview-unavailable"),
        ("best", "picker-best-matches"),
        ("closest", "picker-closest-matches"),
        ("pasted", "picker-pasted-list"),
        ("references", "picker-references"),
        ("detailsAdd", "picker-details-add"),
        ("clear", "picker-clear-search"),
        ("choose", "picker-choose-library-menu"),
        ("sampleReferences", "setup-sample-title"),
        ("ownLibrary", "setup-own-library"),
        ("practiceConfirm", "picker-native-practice-confirm"),
        ("practiceResult", "picker-native-practice-result"),
        ("loginOfferTurnOn", "picker-native-login-offer-turn-on"),
        ("loginOfferNotNow", "picker-native-login-offer-not-now"),
        ("updateOfferTitle", "app-update-offer-title"),
        ("updateOfferBody", "updates-available-body"),
        ("syncAlertTitle", "sync-alert-title"),
        ("syncAlertBody", "sync-alert-body"),
        ("noticeRestartAction", "picker-native-notice-restart-action"),
        ("dismissNotice", "picker-native-notice-dismiss"),
        ("chooseTitle", "picker-native-choose-title"),
        ("useZotero", "choice-use-zotero"),
        ("zoteroLibraryHint", "choice-zotero-help"),
        ("zoteroPresenceUnknown", "app-failure-find-zotero"),
        ("usePreviousZotero", "picker-native-use-previous-zotero"),
        ("previousZoteroUnreadable", "picker-native-previous-zotero-unreadable"),
        ("chooseLibraryFile", "choice-library-file"),
        ("cancel", "writing-cancel"),
        ("chooseHint", "picker-native-choose-hint"),
        ("findSource", "picker-find-source-unnamed"),
        ("reload", "picker-reload-library"),
        ("reloading", "library-reloading-unnamed"),
        ("library", "picker-library-region"),
        ("libraryPassageChanged", "library-window-passage-changed"),
        ("libraryReferenceChanged", "library-window-reference-changed"),
        ("cited", "picker-native-cited"),
        ("showAs", "citation-details-form"),
        ("locatorType", "picker-native-locator-type"),
        ("page", "locator-page"),
        ("before", "citation-details-prefix"),
        ("beforeExample", "picker-native-before-example"),
        ("afterExample", "picker-native-after-example"),
        ("after", "citation-details-suffix"),
        ("copyCitation", "picker-native-copy-citation"),
        ("largerPicker", "picker-larger-picker"),
        ("copyKey", "picker-native-copy-key"),
        ("windowDocument", "picker-native-window-document"),
        ("windowDocumentEmpty", "picker-native-window-document-empty"),
        ("windowCited", "picker-native-window-cited"),
        ("windowCitedEmpty", "picker-native-window-cited-empty"),
        ("windowInbox", "picker-native-window-inbox"),
        ("windowInboxEmpty", "picker-native-window-inbox-empty"),
        ("windowShare", "picker-native-window-share"),
        ("windowShareEmpty", "picker-native-window-share-empty"),
        ("cite", "picker-native-cite"),
        ("reviewAdditions", "picker-native-review-additions"),
        ("add", "key-add-to-citation"),
        ("remove", "key-remove-from-citation"),
        ("actionsTitle", "palette-actions-title"),
        ("searchResults", "picker-search-results"),
        ("formatLabel", "picker-format-label"),
        ("currentFormat", "picker-format-current"),
        ("pickerWindow", "app-window-picker"),
        ("settingsWindow", "app-window-settings"),
        ("settingsSearch", "settings-search"),
        ("settingsSearchResults", "settings-results"),
        ("startupDisabledByUser", "settings-windows-startup-disabled-by-user"),
        ("startupDisabledByPolicy", "settings-windows-startup-disabled-by-policy"),
        ("startupEnabledByPolicy", "settings-windows-startup-enabled-by-policy"),
        ("startupReadFailed", "settings-windows-startup-read-failed"),
        ("startupChangeFailed", "settings-windows-startup-change-failed"),
        ("formatDefault", "picker-pick-heading-default"),
        ("formatForOne", "picker-pick-heading-this-paste"),
        ("changeFormat", "picker-change-format"),
        ("editPage", "picker-native-edit-page"),
        ("returnKey", "picker-native-return"),
        ("details", "picker-citation-details"),
        ("peek", "palette-peek"),
        ("openSource", "picker-native-open-source"),
        ("keepOrder", "picker-keep-my-order"),
        ("orderStyle", "picker-order-style"),
        ("orderKept", "picker-order-kept"),
        ("undo", "picker-undo"),
        ("density", "picker-native-density"),
        ("compact", "general-density-compact"),
        ("comfortable", "general-density-comfortable"),
        ("appearance", "look-appearance"),
        ("system", "look-system"),
        ("light", "look-light"),
        ("dark", "look-dark"),
        ("moveEarlier", "picker-native-move-earlier"),
        ("moveLater", "picker-native-move-later"),
        ("searchFromScreen", "picker-native-search-from-screen"),
        ("snipNoText", "picker-native-snip-no-text"),
        ("ocrIdentity", "picker-native-ocr-identity"),
        ("ocrLanguage", "picker-native-ocr-language"),
        ("ocrUnavailable", "picker-native-ocr-unavailable"),
        ("suggestClipboard", "picker-native-suggest-clipboard"),
        ("dismissSuggestion", "picker-dismiss"),
        ("snipUnavailable", "picker-native-snip-unavailable"),
        ("screenRecordingRequired", "picker-native-screen-recording-required"),
        (
            "allowScreenRecording",
            ibis_core::contract::picker::PickerFix::AllowScreenRecording.label_id(),
        ),
        ("screenRecordingRestart", "picker-native-screen-recording-restart"),
        ("restartIbis", "picker-native-restart-ibis"),
        ("copiedScreenshot", "picker-native-copied-screenshot"),
        (
            "useCopiedScreenshot",
            ibis_core::contract::picker::PickerFix::UseCopiedScreenshot.label_id(),
        ),
        ("readingScreenText", "picker-native-reading-screen-text"),
        ("secureInputShortcut", "picker-native-secure-input-shortcut"),
        ("timedOut", "error-timed-out"),
        ("disconnected", "picker-native-engine-disconnected"),
        ("invalidFrame", "picker-native-engine-invalid"),
        ("editorDeliveryUnconfirmed", "picker-native-editor-delivery-unconfirmed"),
        ("wrongPeer", "picker-native-engine-peer"),
        ("newerEngine", "picker-native-engine-newer"),
        ("noEngine", "picker-native-engine-launch"),
        ("busy", "picker-native-engine-busy"),
        ("changed", "picker-native-engine-changed"),
        ("requestFailed", "picker-native-request-failed"),
        ("done", "home-done"),
        ("aboutMission", "about-mission"),
        ("aboutLinks", "about-links"),
        ("aboutWebsite", "about-website"),
        ("aboutSource", "about-source"),
        ("aboutProblem", "about-problem"),
        ("aboutFree", "about-free"),
        ("whatsNew", "app-tray-whats-new"),
        ("readerFind", "reader-find"),
        ("readerFindTip", "reader-find-tip"),
        ("readerQuickLook", "reader-quick-look"),
        ("readerPage", "locator-page"),
        ("readerPrintedPage", "reader-printed-page"),
        ("readerPrinted", "reader-printed"),
        ("readerPrintedTip", "reader-printed-tip"),
        ("readerQuote", "reader-quote"),
        ("readerQuoteTip", "reader-quote-tip"),
        ("readerQuoteNeeds", "reader-quote-needs"),
        ("readerQuoteCopied", "reader-quote-copied"),
        ("readerQuoteFailed", "reader-quote-failed"),
        ("readerCite", "reader-cite"),
        ("readerCiteTip", "picker-native-return"),
        ("readerNoMatches", "reader-no-matches"),
        ("readerPreviousMatch", "reader-previous-match"),
        ("readerNextMatch", "reader-next-match"),
        ("readerCloseFind", "reader-close-find"),
        ("readerCloseFindTip", "reader-close-find-tip"),
        ("readerPages", "reader-pages"),
        ("readerPageThumbnails", "reader-page-thumbnails"),
        ("readerRecentlyCited", "reader-recently-cited"),
        ("addReferenceMenu", "picker-add-reference"),
        ("useOnce", "picker-why-use-once"),
        ("showPreview", "picker-why-show-preview"),
        ("serviceNeedsPassage", "app-service-needs-passage"),
        ("serviceNeedsDoi", "app-service-needs-doi"),
        ("unsupportedManuscript", "verify-unsupported-file"),
        ("readerOpenInZotero", "reader-open-in-zotero"),
        ("readerOpenInZoteroTip", "reader-open-in-zotero-tip"),
        ("useReferences", "picker-native-use-references"),
        ("copiedPaste", "picker-native-copied-paste"),
        ("bibliographyCopied", "picker-native-bibliography-copied"),
        ("bibliographySaved", "picker-native-bibliography-saved"),
        ("copyFile", "home-copy-file"),
        ("dragFile", "picker-row-drag-file"),
        ("packNumbered", "home-pack-numbered"),
    ];
    let with_args = with_args();
    let login_item = [
        ("loginItemNeedsApproval", "general-login-needs-approval"),
        ("loginItemRefused", "general-login-refused"),
        ("loginItemUnavailable", "general-login-unreadable"),
    ];
    fixed
        .into_iter()
        .map(|(key, id)| (key, crate::catalogue::say(language, id, &[])))
        .chain(
            with_args
                .into_iter()
                .map(|(key, id, name, value)| (key, crate::catalogue::say(language, id, &[(name, value)]))),
        )
        .chain(WITH_TWO.into_iter().map(|(key, id, first, second)| {
            (
                key,
                crate::catalogue::say(language, id, &[(first, VALUE), (second, VALUE_2)]),
            )
        }))
        .chain(login_item.into_iter().map(|(key, id)| {
            (
                key,
                crate::catalogue::say(language, id, &[("name", VALUE), ("platform", "macos")]),
            )
        }))
        .collect()
}

/// What macOS shows for Ibis outside its windows (Shortcuts, Spotlight, Siri,
/// the Control Center control, permission prompts and the Services menu), by
/// the strings file macOS reads it from: the `intent-*` messages, phrases in
/// `AppShortcuts`, the rest in `Localizable`; the Info.plist's usage
/// descriptions in `InfoPlist`, keyed by their Info.plist key; its Services
/// in `ServicesMenu`, keyed by their English title. A message without variables is keyed by its id, which the
/// Swift source names; one with variables by its English text, with each
/// variable as macOS writes it, `${name}`, as macOS keys phrases and
/// parameter summaries.
pub fn system_words(language: Language) -> BTreeMap<&'static str, BTreeMap<String, String>> {
    let mut tables: BTreeMap<&'static str, BTreeMap<String, String>> = BTreeMap::new();
    for (id, variables) in crate::catalogue::parity::variables(crate::catalogue::SOURCE) {
        if !id.starts_with("intent-") {
            continue;
        }
        let placeholders: Vec<(String, String)> = variables
            .iter()
            .map(|name| (name.clone(), format!("${{{name}}}")))
            .collect();
        let args: Vec<(&str, &str)> = placeholders
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        // Plain text: macOS matches phrases and keys as they are written.
        let key = if variables.is_empty() {
            id.clone()
        } else {
            crate::catalogue::text_in(Language::English, &id, None, &args).unwrap_or_else(|| id.clone())
        };
        let table = if id.starts_with("intent-phrase-") {
            "AppShortcuts"
        } else {
            "Localizable"
        };
        tables.entry(table).or_default().insert(
            key,
            crate::catalogue::text_in(language, &id, None, &args).unwrap_or_else(|| id.clone()),
        );
    }
    let words = |id: &str| crate::catalogue::text_in(language, id, None, &[]).unwrap_or_else(|| id.to_owned());
    for (key, id) in [
        ("NSAppleEventsUsageDescription", "macos-usage-apple-events"),
        ("NSScreenCaptureUsageDescription", "macos-usage-screen-capture"),
    ] {
        tables.entry("InfoPlist").or_default().insert(key.to_owned(), words(id));
    }
    for id in ["macos-service-cite", "macos-service-doi"] {
        let english = crate::catalogue::text_in(Language::English, id, None, &[]).unwrap_or_else(|| id.to_owned());
        tables.entry("ServicesMenu").or_default().insert(english, words(id));
    }
    tables
}

/// The Obsidian plugin's words: every `obsidian-*` message, named by the rest
/// of its id in camel case, with each variable left as `{name}` for the
/// plugin to fill in.
pub fn obsidian_words(language: Language) -> BTreeMap<String, PluginWord> {
    let mut words = plugin_words("obsidian-", language);
    words.insert(
        "defaultStyle".into(),
        PluginWord::Text(crate::outputs::DEFAULT_STYLE.into()),
    );
    for (name, id) in [
        ("moveEarlier", "picker-native-move-earlier"),
        ("moveLater", "picker-native-move-later"),
    ] {
        words.insert(name.into(), PluginWord::Text(crate::catalogue::say(language, id, &[])));
    }
    words.insert(
        "removeWork".into(),
        PluginWord::Text(crate::catalogue::say(
            language,
            "word-pane-remove",
            &[("title", "{title}")],
        )),
    );
    words.insert("locatorTerms".into(), PluginWord::Choices(locator_terms(language)));
    words
}

/// The sidebar shares the pane's picker, citation actions and error words.
pub fn google_docs_words(language: Language) -> WordPaneWords {
    let mut pane = word_pane_words(language);
    pane.words.extend(plugin_words("google-docs-", language));
    pane.words.insert(
        "disconnect".into(),
        PluginWord::Text(crate::catalogue::say(language, "ai-apps-disconnect", &[])),
    );
    pane.words.insert(
        "app".into(),
        PluginWord::Text(crate::catalogue::say(language, "picker-native-app", &[])),
    );
    pane
}

/// One of a plugin's words.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum PluginWord {
    Text(String),
    /// Ordered (wire value, translated label) pairs for native choices.
    Choices(Vec<(String, String)>),
    /// Preset, menu action and format name for the copy confirmation.
    Exports(Vec<(String, String, String)>),
    /// A message with `$count`, as the text for each plural category of the
    /// language whose rules format it, `{count}` where the number goes. The
    /// plugin picks one with `Intl.PluralRules` for `rules`, and `other`
    /// where it finds none, as Apple's stringsdict and Android's plurals do
    /// (decision 0080).
    Counted {
        /// The language whose plural rules chose these forms: the
        /// interface language, or English where it lacks the message.
        rules: &'static str,
        forms: BTreeMap<&'static str, String>,
    },
}

/// The Word pane's words, which `ibis word serve` hands the pane: every
/// `word-pane-*` message as [`obsidian_words`] names them, and the locator
/// terms by their CSL names.
#[derive(Debug, serde::Serialize)]
pub struct WordPaneWords {
    pub language: &'static str,
    /// `ltr` or `rtl`, as HTML's `dir` takes it.
    pub direction: &'static str,
    pub words: BTreeMap<String, PluginWord>,
    pub terms: Vec<(String, String)>,
    /// The picker's own words the pane draws its rows with: each section's
    /// heading by its kind, and `in-citation` for a chosen row.
    pub picker: BTreeMap<&'static str, String>,
}

fn locator_terms(language: Language) -> Vec<(String, String)> {
    use ibis_core::contract::LocatorTerm;
    let mut terms = LocatorTerm::ALL;
    terms.sort_by_key(|term| match term {
        LocatorTerm::Page => 0,
        LocatorTerm::Chapter => 1,
        LocatorTerm::Section => 2,
        LocatorTerm::Paragraph => 3,
        _ => 4,
    });
    terms
        .into_iter()
        .map(|term| {
            let id = crate::catalogue::id("locator", term);
            (
                id["locator-".len()..].to_owned(),
                crate::catalogue::say(language, &id, &[]),
            )
        })
        .collect()
}

pub fn word_pane_words(language: Language) -> WordPaneWords {
    let mut words = plugin_words("word-pane-", language);
    words.insert(
        "libraryKept".into(),
        PluginWord::Text(crate::catalogue::say(language, "app-library-not-refreshed", &[])),
    );
    words.insert(
        "defaultStyle".into(),
        PluginWord::Text(crate::outputs::DEFAULT_STYLE.into()),
    );
    let exports = [
        ("bibtex", "picker-row-copy-bibtex"),
        ("ris", "picker-row-copy-ris"),
        ("csl-json", "picker-row-copy-csl-json"),
        (crate::outputs::READING_LIST, "word-pane-reading-list"),
    ]
    .into_iter()
    .filter_map(|(id, label)| {
        let output = crate::outputs::find(id)?;
        Some((
            id.into(),
            crate::catalogue::say(language, label, &[]),
            super::output_name(&output, language),
        ))
    })
    .collect();
    words.insert("exportFormats".into(), PluginWord::Exports(exports));
    WordPaneWords {
        language: language.tag(),
        direction: match crate::catalogue::direction_in(language) {
            ibis_core::contract::Direction::RightToLeft => "rtl",
            ibis_core::contract::Direction::LeftToRight => "ltr",
        },
        words,
        terms: locator_terms(language),
        picker: [
            ("chosen", "picker-chosen-references", None),
            ("best", "picker-best-matches", None),
            ("closest", "picker-closest-matches", None),
            ("pasted", "picker-pasted-list", None),
            ("cited-here", "picker-recent-heading", Some("cited")),
            ("recently-added", "picker-recent-heading", Some("added")),
            ("in-citation", "picker-native-cited", None),
            ("unconfirmed", "picker-delivery-app-unconfirmed-generic", None),
        ]
        .into_iter()
        .map(|(name, id, state)| {
            let args: Vec<(&str, &str)> = state.map(|state| ("state", state)).into_iter().collect();
            (name, crate::catalogue::say(language, id, &args))
        })
        .collect(),
    }
}

/// The variable a plugin word is counted by.
const COUNT: &str = "count";

/// Every message whose id starts with `prefix`, named by the rest of its id
/// in camel case, with each variable left as `{name}` for a plugin to fill in.
fn plugin_words(prefix: &str, language: Language) -> BTreeMap<String, PluginWord> {
    let mut words: BTreeMap<_, _> = crate::catalogue::parity::variables(crate::catalogue::SOURCE)
        .into_iter()
        .filter_map(|(id, variables)| {
            let rest = id.strip_prefix(prefix)?;
            let placeholders: Vec<(String, String)> = variables
                .iter()
                .filter(|name| *name != COUNT)
                .map(|name| (name.clone(), format!("{{{name}}}")))
                .collect();
            let args: Vec<(&str, &str)> = placeholders
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            let word = if variables.contains(COUNT) {
                counted(language, &id, &args)
            } else {
                PluginWord::Text(crate::catalogue::say(language, &id, &args))
            };
            Some((camel(rest), word))
        })
        .collect();
    let preview = if language.review() == ibis_core::contract::Review::Machine {
        crate::catalogue::say(language, "language-preview", &[])
    } else {
        String::new()
    };
    words.insert("languagePreview".to_owned(), PluginWord::Text(preview));
    words
}

/// `id` for each plural category of the language that formats it, with the
/// category's first sample and that number then written back as `{count}`. A
/// translation that writes the number as a word (`one`) keeps it.
fn counted(language: Language, id: &str, args: &[(&str, &str)]) -> PluginWord {
    let rules = crate::catalogue::rules_language(language, id).tag();
    PluginWord::Counted {
        rules,
        forms: crate::catalogue::parity::samples(rules)
            .into_iter()
            .filter_map(|(category, numbers)| Some((category, counted_with(language, id, args, *numbers.first()?))))
            .collect(),
    }
}

fn counted_with(language: Language, id: &str, args: &[(&str, &str)], number: u32) -> String {
    let text =
        crate::catalogue::counted_in(language, id, args, &[(COUNT, number as usize)]).unwrap_or_else(|| id.to_owned());
    text.replacen(&number.to_string(), &format!("{{{COUNT}}}"), 1)
}

/// `kebab-case` as `camelCase`.
fn camel(kebab: &str) -> String {
    let mut parts = kebab.split('-');
    let mut name = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let mut letters = part.chars();
        if let Some(first) = letters.next() {
            name.extend(first.to_uppercase());
            name.push_str(letters.as_str());
        }
    }
    name
}

/// Words with two values, in the order the shell passes them.
const WITH_TWO: [(&str, &str, &str, &str); 2] = [
    ("readerPageOf", "reader-page-of", "index", "count"),
    ("readerMatch", "reader-match", "index", "count"),
];

/// Words with one argument a shell fills in, or the engine fixes. The value
/// is `{IBIS_VALUE}` where the shell fills it in.
fn with_args() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        ("citedHere", "picker-recent-heading", "state", "cited"),
        ("readerPageUnavailable", "reader-page-unavailable", "index", VALUE),
        ("removeFilter", "picker-remove-filter", "filter", VALUE),
        ("addNamed", "picker-add-named", "name", VALUE),
        ("removeNamed", "picker-remove-named", "name", VALUE),
        ("peekNamed", "picker-peek-named", "name", VALUE),
        ("checkDocument", "picker-native-check-document", "name", VALUE),
        ("lastAiRequest", "picker-tray-last-ai-request", "time", VALUE),
        ("spotlightNamedLibrary", "picker-spotlight-named-library", "name", VALUE),
        ("rememberedFormat", "picker-format-menu-remembered", "format", VALUE),
        ("recentlyAdded", "picker-recent-heading", "state", "added"),
        ("paste", "picker-bar-paste", "app", VALUE),
        ("accessTitle", "picker-native-access-title", "app", VALUE),
        ("accessWhy", "picker-native-access-why", "app", VALUE),
        ("accessTurnOn", "picker-native-access-turn-on", "app", VALUE),
        ("token", "picker-native-token", "citation", VALUE),
        ("settingsNoResults", "settings-no-results", "query", VALUE),
        (
            "shortcutNeedsCtrlOrAlt",
            "picker-native-shortcut-needs-modifier",
            "platform",
            "windows",
        ),
        ("loginItem", "general-login-label", "platform", "macos"),
        ("pasteNeedsAccess", "general-paste-guide-why", "platform", "macos"),
        ("formatRememberFor", "picker-native-remember-format", "app", VALUE),
        ("formatHeld", "picker-format-held", "format", VALUE),
        ("shortcutCardTitle", "onboarding-card-title", "value", VALUE),
        ("shortcutCardTaken", "onboarding-card-taken", "value", VALUE),
        ("formatLibraryUsual", "picker-native-use-usual", "format", VALUE),
        ("formatForget", "picker-native-forget-format", "app", VALUE),
        ("aboutVersion", "about-version", "version", VALUE),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{parity, source};
    use std::collections::BTreeSet;

    /// A table holds one form of each word, so a shell cannot choose a plural
    /// or any other form by the value it fills in. Words that need one come
    /// from the engine, as `PickerState::added_label` does (decision 0080).
    #[test]
    fn no_shell_word_fills_in_a_value_a_language_selects_on() {
        let filled = with_args()
            .into_iter()
            .filter(|(_, _, _, value)| *value == VALUE)
            .map(|(key, id, name, _)| (key, id, name))
            .chain(
                WITH_TWO
                    .into_iter()
                    .flat_map(|(key, id, first, second)| [(key, id, first), (key, id, second)]),
            )
            .chain(
                ["loginItemNeedsApproval", "loginItemRefused", "loginItemUnavailable"]
                    .into_iter()
                    .zip([
                        "general-login-needs-approval",
                        "general-login-refused",
                        "general-login-unreadable",
                    ])
                    .map(|(key, id)| (key, id, "name")),
            );
        let selectors = Language::ALL.map(|language| (language, parity::selectors(source(language))));
        let mut found = Vec::new();
        for (key, id, name) in filled {
            for (language, selectors) in &selectors {
                if selectors.get(id).is_some_and(|names| names.contains(name)) {
                    found.push(format!(
                        "{key} ({id}) fills in ${name}, which {} selects on",
                        language.tag()
                    ));
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }

    /// The plugin fills in each variable as it is, so no translation may
    /// choose a form by one but `$count`, which it gets a form for each
    /// plural category of (decision 0080).
    #[test]
    fn no_plugin_word_selects_on_what_the_plugin_fills_in() {
        let selectors = Language::ALL.map(|language| (language, parity::selectors(source(language))));
        let mut found = Vec::new();
        for (id, variables) in parity::variables(crate::catalogue::SOURCE) {
            if !id.starts_with("obsidian-") && !id.starts_with("word-pane-") {
                continue;
            }
            for (language, selectors) in &selectors {
                for name in selectors
                    .get(&id)
                    .into_iter()
                    .flat_map(|names| names.intersection(&variables))
                    .filter(|name| *name != COUNT)
                {
                    found.push(format!("{id} selects on ${name} in {}", language.tag()));
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }

    /// Each counted word is the same for every number of a plural category,
    /// so the plugin's choice by category is the catalogue's choice by
    /// number: a key that is a number (`[0]`) would split one, and a number
    /// written into the text would be taken for the count.
    #[test]
    fn counted_words_agree_across_each_category() {
        let numbered = Language::ALL.map(|language| (language, parity::numbered(source(language))));
        let mut found = Vec::new();
        for (id, variables) in parity::variables(crate::catalogue::SOURCE) {
            if !(id.starts_with("obsidian-") || id.starts_with("word-pane-")) || !variables.contains(COUNT) {
                continue;
            }
            let placeholders: Vec<(String, String)> = variables
                .iter()
                .filter(|name| *name != COUNT)
                .map(|name| (name.clone(), format!("{{{name}}}")))
                .collect();
            let args: Vec<(&str, &str)> = placeholders.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
            for (language, numbered) in &numbered {
                let language = *language;
                for name in numbered
                    .get(&id)
                    .into_iter()
                    .flat_map(|names| names.intersection(&variables))
                {
                    found.push(format!("{id} keys ${name} by a number in {}", language.tag()));
                }
                let rules = crate::catalogue::rules_language(language, &id).tag();
                for (category, numbers) in parity::samples(rules) {
                    for &number in &numbers {
                        let text = crate::catalogue::counted_in(language, &id, &args, &[(COUNT, number as usize)])
                            .unwrap_or_default();
                        if text.matches(&number.to_string()).count() > 1 {
                            found.push(format!(
                                "{id} in {} writes {number} more than once: {text}",
                                language.tag()
                            ));
                        }
                    }
                    let forms: BTreeSet<String> = numbers
                        .iter()
                        .map(|&number| counted_with(language, &id, &args, number))
                        .collect();
                    if forms.len() > 1 {
                        found.push(format!(
                            "{id} in {} differs within {category}: {forms:?}",
                            language.tag()
                        ));
                    }
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }

    #[test]
    fn counted_words_have_a_text_for_each_category() {
        let words = word_pane_words(Language::English).words;
        assert_eq!(
            words["citedTimes"],
            PluginWord::Counted {
                rules: "en-US",
                forms: BTreeMap::from([
                    ("one", "cited {count} time".to_owned()),
                    ("other", "cited {count} times".to_owned()),
                ]),
            }
        );
        assert_eq!(
            words["copied"],
            PluginWord::Counted {
                rules: "en-US",
                forms: BTreeMap::from([
                    ("one", "Copied {count} work as \u{2068}{format}\u{2069}.".to_owned()),
                    ("other", "Copied {count} works as \u{2068}{format}\u{2069}.".to_owned()),
                ]),
            }
        );
        let PluginWord::Counted { forms, .. } = &words["cluesReady"] else {
            panic!("cluesReady is counted");
        };
        assert_eq!(forms["other"], "{count} of \u{2068}{total}\u{2069} ready");
    }

    #[test]
    fn plugin_preview_follows_the_registered_review_state() {
        for language in Language::ALL {
            let expected = match language.review() {
                ibis_core::contract::Review::Machine => crate::catalogue::say(language, "language-preview", &[]),
                ibis_core::contract::Review::Reviewed => String::new(),
            };
            for words in [obsidian_words(language), word_pane_words(language).words] {
                assert_eq!(words["languagePreview"], PluginWord::Text(expected.clone()));
            }
        }
    }

    #[test]
    fn obsidian_words_leave_variables_for_the_plugin() {
        let words = obsidian_words(Language::English);
        assert_eq!(
            words["noMatches"],
            PluginWord::Text("No matching references".to_owned())
        );
        assert_eq!(
            words["openNoteFor"],
            PluginWord::Text("Open note for \u{2068}{key}\u{2069}".to_owned())
        );
        assert!(words.keys().all(|name| !name.contains('-')));
    }

    #[test]
    fn the_word_pane_has_its_words_terms_and_direction() {
        let pane = word_pane_words(Language::English);
        assert_eq!((pane.language, pane.direction), ("en-US", "ltr"));
        assert_eq!(pane.terms[0].0, "page");
        let terms: BTreeMap<_, _> = pane.terms.into_iter().collect();
        assert_eq!(terms["sub-verbo"], "Sub verbo");
        assert_eq!(terms.len(), ibis_core::contract::LocatorTerm::ALL.len());
        let PluginWord::Exports(exports) = &pane.words["exportFormats"] else {
            panic!()
        };
        assert_eq!(exports.len(), 4);
        assert!(
            exports
                .iter()
                .all(|(id, label, name)| !label.is_empty() && !name.is_empty() && crate::outputs::find(id).is_some())
        );
        assert_eq!(
            pane.words["citeAgain"],
            PluginWord::Text("Search for \u{2068}{title}\u{2069}".to_owned())
        );
        assert_eq!(pane.picker["best"], "Best matches");
        assert_eq!(pane.picker["cited-here"], "Cited here recently");
    }
}
