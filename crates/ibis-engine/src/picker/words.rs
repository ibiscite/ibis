//! Swift renders these short, catalogue-owned labels before the daemon opens.
use ibis_core::contract::Language;
use ibis_core::contract::picker::{DeliveryEffect, PasteUncertainty};
use ibis_core::destination::{CopyReason, System};
use std::collections::BTreeMap;

pub(super) const COPIED: &str = "picker-native-copied";

pub fn shell_words(language: Language) -> BTreeMap<&'static str, String> {
    let fixed = [
        ("app", "picker-native-app"),
        ("accessDrag", "picker-native-access-drag"),
        ("about", "settings-about"),
        ("settings", "app-tray-settings"),
        ("checkForUpdates", "app-tray-update"),
        ("settingsSaveFailed", "settings-choice-failed"),
        ("settingsReadFailed", "picker-native-settings-read-failed"),
        ("largerText", "backup-setting-larger-text"),
        ("settingsReplaceLibrary", "picker-native-settings-replace-library"),
        ("settingsPasteReady", "picker-native-settings-paste-ready"),
        (
            "settingsPasteAccessNeeded",
            "picker-native-settings-paste-access-needed",
        ),
        ("loginItemRemove", "picker-native-login-item-remove"),
        ("noLibrarySelected", "library-none-chosen"),
        ("pasteTryAgain", "picker-native-paste-step-return"),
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
        ("resetPosition", "picker-native-reset-position"),
        ("shortcuts", "settings-shortcuts"),
        ("recordShortcut", "shortcuts-record"),
        ("restoreShortcut", "shortcuts-use-default"),
        ("shortcutNotAssigned", "shortcuts-not-assigned"),
        ("shortcutInvalid", "shortcuts-refusal-invalid"),
        ("shortcutNeedsModifier", "picker-native-shortcut-needs-modifier"),
        ("shortcutReserved", "shortcuts-refusal-app-shortcut"),
        ("shortcutInUse", "shortcuts-refusal-in-use"),
        ("shortcutNotSaved", "picker-native-shortcut-not-saved"),
        ("quit", "picker-native-quit"),
        ("allowPaste", "picker-native-allow-paste"),
        ("openLibrary", "picker-native-open-library"),
        ("missingShortcut", "picker-native-shortcut-unavailable"),
        ("search", "picker-search-label"),
        ("startOver", "picker-native-start-over"),
        ("format", "picker-native-format"),
        ("best", "picker-best-matches"),
        ("closest", "picker-closest-matches"),
        ("pasted", "picker-pasted-list"),
        ("references", "picker-references"),
        ("clear", "picker-clear-search"),
        ("choose", "picker-choose-library-menu"),
        ("sampleReferences", "setup-sample-title"),
        ("ownLibrary", "setup-own-library"),
        ("practiceConfirm", "picker-native-practice-confirm"),
        ("practiceResult", "picker-native-practice-result"),
        ("loginOfferTurnOn", "picker-native-login-offer-turn-on"),
        ("loginOfferNotNow", "picker-native-login-offer-not-now"),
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
        ("library", "picker-library-region"),
        ("cited", "picker-native-cited"),
        ("showAs", "citation-details-form"),
        ("locatorType", "picker-native-locator-type"),
        ("page", "locator-page"),
        ("before", "citation-details-prefix"),
        ("beforeExample", "picker-native-before-example"),
        ("afterExample", "picker-native-after-example"),
        ("after", "citation-details-suffix"),
        ("copyCitation", "picker-native-copy-citation"),
        ("add", "key-add-to-citation"),
        ("remove", "key-remove-from-citation"),
        ("actionsTitle", "palette-actions-title"),
        ("settingsSearch", "settings-search"),
        ("settingsSearchResults", "settings-results"),
        ("formatDefault", "picker-pick-heading-default"),
        ("formatForOne", "picker-pick-heading-this-paste"),
        ("changeFormat", "picker-change-format"),
        ("editPage", "picker-native-edit-page"),
        ("returnKey", "picker-native-return"),
        ("details", "picker-citation-details"),
        ("peek", "palette-peek"),
        ("openSource", "picker-native-open-source"),
        ("keepOrder", "picker-keep-my-order"),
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
        ("copyFailed", "picker-native-copy-failed"),
        ("pasteCtrlHeld", "picker-native-paste-ctrl-held"),
        ("pasteVHeld", "picker-native-paste-v-held"),
        ("pasteCtrlAndVHeld", "picker-native-paste-ctrl-and-v-held"),
        ("secureInputShortcut", "picker-native-secure-input-shortcut"),
        ("disconnected", "picker-native-engine-disconnected"),
        ("invalidFrame", "picker-native-engine-invalid"),
        ("wrongPeer", "picker-native-engine-peer"),
        ("newerEngine", "picker-native-engine-newer"),
        ("noEngine", "picker-native-engine-launch"),
        ("busy", "picker-native-engine-busy"),
        ("changed", "picker-native-engine-changed"),
        ("requestFailed", "picker-native-request-failed"),
    ];
    const VALUE: &str = "{IBIS_VALUE}";
    let with_args = [
        ("copiedWithReason", "picker-native-copied-with-reason", "reason", VALUE),
        ("citedHere", "picker-recent-heading", "state", "cited"),
        ("recentlyAdded", "picker-recent-heading", "state", "added"),
        ("paste", "picker-bar-paste", "app", VALUE),
        ("removedToken", "undo-removed", "reference", VALUE),
        ("accessTitle", "picker-native-access-title", "app", VALUE),
        ("accessWhy", "picker-native-access-why", "app", VALUE),
        ("accessTurnOn", "picker-native-access-turn-on", "app", VALUE),
        ("referenceCount", "picker-native-reference-count", "count", VALUE),
        ("findLibrary", "picker-native-find-library", "name", VALUE),
        ("libraryMissing", "picker-native-library-missing", "name", VALUE),
        ("token", "picker-native-token", "citation", VALUE),
        ("settingsNoResults", "settings-no-results", "query", VALUE),
        ("loginItem", "general-login-label", "platform", "macos"),
        ("pasteNeedsAccess", "general-paste-guide-why", "platform", "macos"),
        ("formatRememberFor", "picker-native-remember-format", "app", VALUE),
        ("formatHeld", "picker-format-held", "format", VALUE),
        ("formatLibraryUsual", "picker-native-use-usual", "format", VALUE),
        ("formatForget", "picker-native-forget-format", "app", VALUE),
    ];
    let login_item = [
        ("loginItemNeedsApproval", "general-login-needs-approval"),
        ("loginItemRefused", "general-login-refused"),
        ("loginItemUnavailable", "general-login-unreadable"),
    ];
    let windows_copy_reasons = [
        ("pasteOff", CopyReason::PasteOff),
        ("pasteNoTarget", CopyReason::NoTarget),
        ("pasteCopyOnly", CopyReason::CopyOnly),
        ("pasteTargetChanged", CopyReason::TargetChanged),
        ("pasteSecureField", CopyReason::SecureField),
        ("pasteUnavailable", CopyReason::PasteUnavailable),
    ];
    let windows_receipts = [
        ("copied", DeliveryEffect::Copied { reason: None }),
        (
            "copiedClipboardChanged",
            DeliveryEffect::Copied {
                reason: Some(CopyReason::ClipboardChanged),
            },
        ),
        (
            "pasteUnknown",
            DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::PartialInput,
            },
        ),
    ];
    fixed
        .into_iter()
        .map(|(key, id)| (key, super::word(language, id, &[])))
        .chain(
            with_args
                .into_iter()
                .map(|(key, id, name, value)| (key, super::word(language, id, &[(name, value)]))),
        )
        .chain(
            windows_copy_reasons
                .into_iter()
                .map(|(key, reason)| (key, super::delivery::recovery(language, System::Windows, None, reason))),
        )
        .chain(windows_receipts.into_iter().map(|(key, effect)| {
            (
                key,
                super::delivery::receipt(language, System::Windows, None, effect).text,
            )
        }))
        .chain(login_item.into_iter().map(|(key, id)| {
            (
                key,
                super::word(language, id, &[("name", VALUE), ("platform", "macos")]),
            )
        }))
        .collect()
}
