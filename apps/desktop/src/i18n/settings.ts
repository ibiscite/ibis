import type { Problem } from "../bindings";
import type { MessageId } from ".";

import { SHORTCUT_ACTIONS, SHORTCUT_REGIONS } from "../../../../website/shared/keys";

export { SHORTCUT_ACTIONS, SHORTCUT_REGIONS };
export type ShortcutProblem = Readonly<{ id: MessageId; args?: Record<string, string>; failure?: Problem }>;
const REFUSAL_IDS = new Set<string>([
  "shortcuts-refusal-invalid", "shortcuts-refusal-needs-modifier", "shortcuts-refusal-app-shortcut",
  "shortcuts-refusal-alt-gr", "shortcuts-refusal-in-use", "shortcuts-refusal-unavailable",
  "shortcuts-refusal-not-saved", "shortcuts-picker-conflict",
]);

/** Native failures already name their catalogue message and arguments. */
export function shortcutRefusalMessage(refusal: unknown): ShortcutProblem {
  const problem = typeof refusal === "object" && refusal !== null ? refusal as Partial<Problem> : null;
  if (problem?.message && REFUSAL_IDS.has(problem.message.id)) {
    return { id: problem.message.id as MessageId, args: problem.message.args, failure: problem as Problem };
  }
  return { id: "shortcuts-failed" };
}

export const SETTINGS_IDS = [
  "settings-ai-apps", "ai-apps-group", "ai-apps-command-line", "ai-apps-description", "ai-apps-words", "command-words",
  "proposals-title", "proposals-description", "proposals-words", "proposals-checking", "proposals-empty", "proposals-from",
  "proposals-apply", "proposals-reject", "proposals-app", "proposals-reject-app", "proposals-applied",
  "proposals-failed", "proposals-read-failed",
  "ai-apps-checking", "ai-apps-not-connected", "ai-apps-connected", "ai-apps-stale", "ai-apps-different", "ai-apps-plugin",
  "ai-apps-connect", "ai-apps-disconnect", "ai-apps-repair", "ai-apps-replace", "ai-apps-command-needed", "ai-apps-failed", "ai-apps-kept",
  "attachment-text-title", "attachment-text-label", "attachment-text-description",
  "attachment-text-words", "attachment-text-empty", "attachment-text-loading",
  "attachment-text-outside-label", "attachment-text-outside-description",
  "general-placement", "general-placement-description", "general-placement-words", "general-placement-centre",
  "general-placement-top-left", "general-placement-top-right", "general-placement-bottom-left", "general-placement-bottom-right",
  "citations-unlisted",
  "citations-documents", "citations-keys", "citations-apps", "citations-forget", "citations-writings", "settings-open-file", "settings-open", "settings-file-description",
  "settings-shortcut-words", "settings-details", "settings-use-default", "settings-default-restored", "settings-undo-default",
  "command-install", "command-install-button", "command-remove", "command-checking", "command-missing", "command-matching", "command-different", "command-foreign", "command-profile", "command-copy", "command-copied", "command-failed",
  "backup-words", "backup-label", "backup-description", "backup-button", "backup-saved",
  "restore-label", "restore-description", "restore-button", "restore-from", "restore-same", "restore-confirm", "restore-cancel", "restore-restarting",
  "backup-change", "backup-note-library", "backup-note-shortcut", "backup-note-repairs",
  "backup-setting-library", "backup-setting-larger-text", "backup-setting-shortcut",
  "backup-value-default", "backup-value-on", "backup-value-off", "backup-value-zotero", "backup-value-zotero-many", "backup-value-zotero-group",
  "backup-problem-not-downloaded", "backup-problem-unreadable", "backup-problem-not-a-backup", "backup-problem-settings-file",
  "backup-problem-newer", "backup-problem-invalid", "backup-problem-settings-unusable", "backup-problem-busy", "backup-problem-changed", "backup-problem-not-saved",
  "citations-key-formats", "citations-style-formats", "citations-filter-formats",
  "look-sample-title-2", "look-sample-title-3",
  "settings-read-only", "settings-newer-title", "settings-newer-description",
  "settings-shortcut-restored",
  "citations-default-description",
  "citations-recent", "citations-recent-description", "citations-recent-words",
  "citations-editor", "citations-editor-description", "citations-editor-words", "citations-editor-address", "citations-editor-address-description",
  "citations-editor-copy", "citations-editor-copied", "citations-editor-port-in-use", "citations-editor-bad-setting", "citations-editor-not-saved",

  "settings-look",
  "settings-citations",
  "settings-search",
  "settings-no-results",
  "settings-results",
  "settings-results-count",
  "settings-surprises-words",
  "settings-read-failed",
  "settings-forget-failed", "settings-open-failed",
  "settings-choice-failed",
  "settings-startup-words",
  "settings-paste-words",
  "settings-appearance-words",
  "look-appearance",
  "look-appearance-description",
  "look-system",
  "look-light",
  "look-dark",
  "look-accent",
  "look-accent-description", "general-rows-description", "look-window-size-description", "look-text-size-description", "citations-keys-description",
  "command-install-description", "settings-about-description", "about-check-description", "settings-advanced-title", "settings-reset-words",
  "look-accent-system",
  "look-accent-ibis",
  "look-accent-words",
  "look-window-size",
  "look-window-small",
  "look-window-medium",
  "look-window-large",
  "look-window-custom",
  "look-window-custom-note",
  "look-text-size",
  "look-default-text",
  "look-larger-text",
  "look-sample-title",
  "look-sample-authors",
  "look-sample-journal",
  "citations-default",
] as const;
