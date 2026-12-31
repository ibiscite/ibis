// SPDX-License-Identifier: MIT
const { Component, EditorSuggest, HoverPopover, ItemView, Keymap, MarkdownRenderChild, MarkdownRenderer, MarkdownView, Modal, Notice, Plugin, PluginSettingTab, Setting, SuggestModal, TFile, addIcon, normalizePath, setIcon } = require("obsidian");
// On a phone or tablet there is no ibis to run: citations show from what a
// computer wrote into the synced data.json, and nothing else runs.
const DESKTOP = require("obsidian").Platform?.isDesktopApp !== false;
const { execFile, spawn } = DESKTOP ? require("child_process") : {};
const { homedir } = DESKTOP ? require("os") : { homedir: () => "" };
const { isAbsolute, join } = DESKTOP ? require("path") : { isAbsolute: () => true, join: (...parts) => parts.join("/") };
const PLATFORM = DESKTOP ? process.platform : "mobile";
// The plugin's words in Obsidian's language, which needs a restart to change.
const WORDS_HERE = WORDS[LANGUAGES[require("obsidian").getLanguage?.()]] ?? WORDS["en-US"];

/**
 * One of the plugin's words, with each `{name}` in it filled in. A counted
 * word takes the form for its `count`'s plural category in the language that
 * formats it, or `other`.
 */
function word(name, values = {}) {
  const chosen = WORDS_HERE[name];
  const text = typeof chosen === "string" ? chosen : chosen.forms[new Intl.PluralRules(chosen.rules).select(values.count)] ?? chosen.forms.other;
  return text.replace(/\{(\w+)\}/g, (whole, key) => (key in values ? String(values[key]) : whole));
}

/** A word written into a note, without the marks that isolate its values on screen. */
function noteWord(name, values = {}) {
  return word(name, values).replace(/[\u2068\u2069]/g, "");
}

// The style from an ibis too old to say which one was chosen in it.
const DEFAULT_STYLE = WORDS_HERE.defaultStyle;
// Without a style, the vault follows the one chosen in Ibis.
const DEFAULTS = { file: "", zotero: false, notes: "References", template: "", suggest: true, trigger: "@", style: "", render: true };
// What starts @ suggestions: any @, an @ inside square brackets, or @@.
const TRIGGERS = { "@": "@", "[@": word("triggerBrackets"), "@@": "@@" };
const LOCAL_COMMAND = "ibis-command";
// The code block that shows a note's reference list, kept current.
const BLOCK = "ibis-bibliography";
// A reference note when no template is chosen. In the front matter Ibis quotes
// each value, so a title with a colon stays one value.
const TEMPLATE = `---
citekey: {{citekey}}
title: {{title}}
authors: {{authors}}
year: {{year}}
type: {{type}}
venue: {{venue}}
doi: {{doi}}
added: {{date}}
---

# {{title}}

{{byline}}{{container}}

{{abstract}}

## ${noteWord("notesHeading")}

`;
const NO_MATCHES = word("noMatches");
const TOO_LONG = word("tooLong");
// The references panel's view type.
const VIEW = "ibis-references";
// How long typing pauses before a search is sent.
const PAUSE_MS = 80;
// Obsidian from Flathub runs in a sandbox: the computer's own ibis is reached
// through flatpak-spawn, which the sandbox allows once Obsidian may talk to Flatpak.
const FLATPAK = PLATFORM === "linux" && !!process.env.FLATPAK_ID;
const APP_ID = OBSIDIAN_APP_IDS[FLATPAK ? "flatpak" : PLATFORM];

// A desktop launch may see a shorter PATH than a terminal. Prefer the
// commands bundled with Ibis on Mac and in the Windows ZIP.
function commands() {
  if (PLATFORM === "win32") {
    const local = process.env.LOCALAPPDATA;
    return [...(local ? [join(local, "Programs", "Ibis", "ibis.exe")] : []), "ibis.exe"];
  }
  const local = join(homedir(), ".local", "bin", "ibis");
  if (PLATFORM === "darwin") {
    return [
      "/Applications/Ibis.app/Contents/MacOS/ibis",
      join(homedir(), "Applications", "Ibis.app", "Contents", "MacOS", "ibis"),
      "ibis", local, "/opt/homebrew/bin/ibis", "/usr/local/bin/ibis",
    ];
  }
  return ["ibis", local, "/usr/local/bin/ibis", "/usr/bin/ibis", "/usr/lib/ibis-nightly/ibis", "/usr/lib/ibis-gtk-dev/ibis"];
}

function host(command, args) {
  return FLATPAK ? ["flatpak-spawn", ["--host", command, ...args]] : [command, args];
}
const MOD = PLATFORM === "darwin" ? "⌘" : "ctrl";
const ALT = PLATFORM === "darwin" ? "⌥" : "alt";
const UPDATE_IBIS = word("updateIbis");
// In the sandbox, the likelier cause is that Obsidian may not reach the computer.
const NOT_INSTALLED = word(FLATPAK ? "flatpakNoHost" : "notInstalled");
// Ibis answers, but neither its app nor these settings name a library.
const NO_LIBRARY_CHOSEN = word("noLibraryChosen");
