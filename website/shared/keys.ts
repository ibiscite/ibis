import { currentPlatform } from "./platform";

export const SHORTCUT_ACTIONS = {
  copyCitation: "shortcuts-action-copy-only",
  chooseSource: "shortcuts-action-choose-source", revealSource: "shortcuts-action-reveal-source", source: "shortcuts-action-source", open: "shortcuts-action-open", changeLast: "shortcuts-action-change-last", copy: "shortcuts-action-copy",
  add: "shortcuts-action-add", move: "shortcuts-action-move", pick: "shortcuts-action-pick", peek: "shortcuts-action-peek", escape: "shortcuts-action-escape",
  format: "shortcuts-action-format", more: "shortcuts-action-more", pin: "shortcuts-action-pin",
  keys: "shortcuts-action-keys", settings: "shortcuts-action-settings", quit: "shortcuts-action-quit",
  undo: "shortcuts-action-undo", textSize: "shortcuts-action-text-size",
  citationMove: "shortcuts-action-citation-move", citationRemove: "shortcuts-action-citation-remove",
  citationReorder: "shortcuts-action-citation-reorder", citationOpen: "shortcuts-action-citation-open", citationFocus: "shortcuts-action-citation-focus", inspector: "shortcuts-action-inspector",
  menuMove: "shortcuts-action-menu-move", menuEnds: "shortcuts-action-menu-ends",
  menuChoose: "shortcuts-action-menu-choose", menuLeave: "shortcuts-action-menu-leave",
} as const;
export const SHORTCUT_REGIONS = {
  search: "shortcuts-region-search", library: "shortcuts-region-library", picker: "shortcuts-region-picker",
  menu: "shortcuts-region-menu", system: "shortcuts-region-system", citation: "shortcuts-region-citation",
} as const;

export type KeyRegion = keyof typeof SHORTCUT_REGIONS;
export type KeyAction = keyof typeof SHORTCUT_ACTIONS;
/** One key binding the picker really handles, in accelerator syntax. */
export type KeyBinding = { region: KeyRegion; action: KeyAction; keys: readonly string[]; otherKeys?: readonly string[]; displayLabel?: string;
  /** The action's words right now, when they differ from the table's (Enter that only copies). */
  label?: typeof SHORTCUT_ACTIONS.copyCitation | "shortcuts-action-find-open" | "shortcuts-action-paste" | "shortcuts-action-send";
  /** The keys are one run, written first to last ("⌘1–9"). */
  run?: true };
/** The app's unset shortcut setting. */
export const DEFAULT_PICKER_SHORTCUT = "CmdOrCtrl+Shift+Y";
/** ⌘1–9 (Ctrl elsewhere): the shown result with that number. */
export const PICK_KEYS = Array.from({ length: 9 }, (_, i) => `CmdOrCtrl+${i + 1}`);

/** Every key the picker handles. The keys overlay, the footer hints and the
 * More menu read their labels from here, so the list cannot drift from them.
 * Add a row only together with the code that handles it. */
export const KEY_TABLE: readonly KeyBinding[] = [
  { region: "search", action: "copy", keys: ["Enter"] },
  // ⌘-click is rowClickAction's toggle; listed with the key that does the same.
  { region: "search", action: "add", keys: ["Shift+Enter", "CmdOrCtrl+Click"] },
  { region: "search", action: "move", keys: ["ArrowDown", "ArrowUp"] },
  // The first nine rows in view, numbered while the command key is held: usePickerKeys.
  { region: "search", action: "pick", keys: PICK_KEYS, run: true },
  // Quick Look's key: Space types a space in the search, so peeking is ⌘Y as in Finder by keyboard.
  { region: "search", action: "peek", keys: ["CmdOrCtrl+Y"] },
  // Search to the citation's last token: usePickerKeys' searchKey.
  { region: "search", action: "citationFocus", keys: ["CmdOrCtrl+ArrowDown"] },
  // A focused citation token: CitationShelf's segmentKeys.
  { region: "citation", action: "citationMove", keys: ["ArrowLeft", "ArrowRight"] },
  { region: "citation", action: "citationReorder", keys: ["Shift+ArrowLeft", "Shift+ArrowRight"] },
  { region: "citation", action: "citationOpen", keys: ["Space", "ArrowUp"] },
  { region: "citation", action: "citationRemove", keys: ["Backspace", "Delete"] },
  { region: "picker", action: "escape", keys: ["Escape"] },
  { region: "picker", action: "format", keys: ["CmdOrCtrl+Shift+F"] },
  { region: "picker", action: "inspector", keys: ["CmdOrCtrl+I"] },
  { region: "picker", action: "more", keys: ["CmdOrCtrl+K"] },
  { region: "picker", action: "pin", keys: ["CmdOrCtrl+Shift+P"] },
  { region: "picker", action: "changeLast", keys: ["CmdOrCtrl+E"] },
  { region: "library", action: "source", keys: ["CmdOrCtrl+O"] },
  { region: "library", action: "chooseSource", keys: ["CmdOrCtrl+Shift+O"], otherKeys: [] },
  // Ctrl+Alt+letter is AltGr on many layouts; Shift opens the alternate elsewhere.
  { region: "library", action: "revealSource", keys: ["Alt+CmdOrCtrl+O"], otherKeys: ["CmdOrCtrl+Shift+O"] },
  { region: "picker", action: "keys", keys: ["CmdOrCtrl+/", "?"] },
  // The notice slot's Undo offer: ui/editUndo.
  { region: "picker", action: "undo", keys: ["CmdOrCtrl+Z"] },
  // ui/Delights' useZoomFeedback, which also takes = and the hyphen.
  { region: "picker", action: "textSize", keys: ["CmdOrCtrl+Plus", "CmdOrCtrl+Minus"] },
  { region: "picker", action: "settings", keys: ["CmdOrCtrl+,"] },
  { region: "picker", action: "quit", keys: ["CmdOrCtrl+Q"] },
  { region: "menu", action: "menuMove", keys: ["ArrowDown", "ArrowUp"] },
  { region: "menu", action: "menuEnds", keys: ["Home", "End"] },
  { region: "menu", action: "menuChoose", keys: ["Enter", "Space"] },
  { region: "menu", action: "menuLeave", keys: ["Tab"] },
];

/** The catalogue and Settings search name Enter by the same current behavior. */
export function shortcutBindings(enterPastes: boolean): readonly KeyBinding[] {
  return KEY_TABLE.map((binding) => binding.action === "copy" && !enterPastes
    ? { ...binding, label: "shortcuts-action-copy-only" } : binding);
}

/** The accelerator a table row lists first for an action. */
export function keysFor(action: KeyAction, mac = currentPlatform() === "macos"): string {
  const binding = KEY_TABLE.find((binding) => binding.action === action);
  return binding ? bindingKeys(binding, mac)[0] ?? "" : "";
}

export const bindingKeys = (binding: KeyBinding, mac: boolean): readonly string[] => mac ? binding.keys : binding.otherKeys ?? binding.keys;

const NAMED: Record<string, [mac: string, other: string]> = {
  enter: ["↵", "Enter"], escape: ["Esc", "Esc"], arrowdown: ["↓", "↓"], arrowup: ["↑", "↑"], arrowleft: ["←", "←"], arrowright: ["→", "→"],
  home: ["Home", "Home"], end: ["End", "End"], tab: ["Tab", "Tab"], space: ["Space", "Space"], backspace: ["⌫", "Backspace"], delete: ["⌦", "Delete"],
  plus: ["+", "Plus"], minus: ["−", "Minus"],
};

/** Modifiers in the order each system's menus write them: ⌃⌥⇧⌘ on macOS,
 * Ctrl+Alt+Shift elsewhere. Anything else is the key, and stays last. */
const MODIFIER_ORDER = { mac: ["⌃", "⌥", "⇧", "⌘"], other: ["Ctrl", "Alt", "Shift", "Super"] };

/** Keys named by a word (Ctrl, Home, Space, click), in English until the app
 * gives their names in its language (i18n). The website shares this file and
 * keeps English; symbols and letters are the same everywhere. */
let keyWord = (label: string): string => label;
export function setKeyWords(name: (label: string) => string) { keyWord = name; }

/** Display order only; accelerator matching retains the original binding. */
function joinKeyLabels(keys: string[], mac: boolean): string {
  const modifiers = mac ? MODIFIER_ORDER.mac : MODIFIER_ORDER.other;
  const order = (key: string) => {
    const index = modifiers.indexOf(key);
    return index < 0 ? modifiers.length : index;
  };
  return keys.sort((a, b) => order(a) - order(b)).map(keyWord).join(mac ? "" : "+");
}

/** A pointer binding such as `CmdOrCtrl+Click`, written as Apple and Microsoft write it: ⌘-click, Ctrl+click. */
const isClick = (accelerator: string) => /(^|\+)Click$/.test(accelerator);

/** A key label in the platform's own words: ⌘ ⌥ ⇧ on macOS, Ctrl Alt Shift elsewhere. */
export function keyLabel(accelerator: string, mac: boolean): string {
  if (isClick(accelerator)) {
    const held = accelerator.slice(0, -"Click".length).replace(/\+$/, "");
    return held ? `${keyLabel(held, mac)}${mac ? "-" : "+"}${keyWord("click")}` : keyWord("Click");
  }
  // "+" separates keys, so a lone "+" or a trailing one is the key itself.
  const parts = accelerator === "+" ? ["+"] : accelerator.split(/\+(?!$)/);
  return joinKeyLabels(parts.map((part) => {
    const named = NAMED[part.toLowerCase()];
    if (named) return mac ? named[0] : named[1];
    return part.length === 1 ? part.toUpperCase() : shortcutLabel(part, mac);
  }), mac);
}

/** One cap per shortcut on every system, written as its menus write it. */
export function keyCapLabels(accelerator: string, mac: boolean): string[] {
  return [keyLabel(accelerator, mac)];
}

/** The aria-keyshortcuts value for an accelerator; empty for a pointer binding, which is no key. */
export function ariaKeys(accelerator: string, mac: boolean): string {
  if (isClick(accelerator)) return "";
  return accelerator.split(/\+(?!$)/).map((part) =>
    part === "CmdOrCtrl" ? (mac ? "Meta" : "Control") : part.length === 1 ? part.toUpperCase() : part).join("+");
}

/** A shortcut as people read it: `⇧⌘Y` on macOS, `Ctrl+Shift+Y` elsewhere. */
export function shortcutLabel(shortcut: string, mac: boolean): string {
  // Settings may spell keys in any case and with the aliases the shortcut
  // parser accepts, such as `CmdOrCtrl` or `KeyR`.
  const names: Record<string, [mac: string, other: string]> = {
    control: ["⌃", "Ctrl"], ctrl: ["⌃", "Ctrl"],
    alt: ["⌥", "Alt"], option: ["⌥", "Alt"],
    shift: ["⇧", "Shift"],
    command: ["⌘", "Super"], cmd: ["⌘", "Super"], super: ["⌘", "Super"], meta: ["⌘", "Super"],
    commandorcontrol: ["⌘", "Ctrl"], cmdorctrl: ["⌘", "Ctrl"], commandorctrl: ["⌘", "Ctrl"], cmdorcontrol: ["⌘", "Ctrl"],
    space: ["Space", "Space"],
  };
  const keys = shortcut.split("+").map((key) => key.trim()).filter(Boolean).map((key) => {
    const known = names[key.toLowerCase()];
    if (known) return mac ? known[0] : known[1];
    const plain = /^(?:Key|Digit)(.)$/i.exec(key)?.[1] ?? key;
    return plain.length === 1 ? plain.toUpperCase() : plain;
  });
  return joinKeyLabels(keys, mac);
}

/** The number a press of ⌘1–9 (Ctrl elsewhere) picks, or null. */
export function pickNumber(e: KeyPress, mac = currentPlatform() === "macos"): number | null {
  const at = PICK_KEYS.findIndex((keys) => matchesAccelerator(e, keys, mac));
  return at < 0 ? null : at + 1;
}

/** The parts of a key press a shortcut depends on. */
export type KeyPress = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

/** The platform's Back key; Search consumes it without leaving the picker. */
export function isBackShortcut(event: KeyPress): boolean {
  return currentPlatform() === "macos"
    ? event.key === "[" && event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey
    : event.key === "ArrowLeft" && event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
}

/** The command modifier on its own: ⌘ on macOS, Ctrl elsewhere. Ctrl+K is
 * "delete to end of line" in macOS text fields, so there only ⌘ counts. */
export function commandKey(e: KeyPress, mac: boolean): boolean {
  return mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

/** ASCII punctuation that non-Latin layouts type on letter keys: Greek ; and
 * Hebrew / on Q, Hebrew ' on W. Dvorak types ' on Q too, so only these pairs count. */
const NON_LATIN_PUNCTUATION: Record<string, string> = { KeyQ: ";/", KeyW: "'" };

/** Whether a key press is an accelerator from the key table, such as `CmdOrCtrl+Q`.
 * Letters match in any case (Caps Lock). When a letter key types anything
 * non-ASCII (Cyrillic й, Hindi ौ, Arabic ؛) or a non-Latin layout's ASCII
 * punctuation (Greek ;, Hebrew /), the physical key decides instead; a Latin
 * layout matches what it types, so AZERTY's Q key is A and Dvorak's Q key is '. */
export function matchesAccelerator(e: KeyPress, accelerator: string, mac: boolean): boolean {
  const parts = accelerator === "+" ? ["+"] : accelerator.split(/\+(?!$)/);
  const key = parts[parts.length - 1] ?? "";
  const modifiers = new Set(parts.slice(0, -1).map((part) => part.toLowerCase()));
  const command = modifiers.has("cmdorctrl") ? commandKey(e, mac) : !e.ctrlKey && !e.metaKey;
  if (!command || e.altKey !== modifiers.has("alt") || e.shiftKey !== modifiers.has("shift")) return false;
  if (e.key.toLowerCase() === key.toLowerCase()) return true;
  if (e.key.length !== 1 || /^[a-z]$/i.test(e.key)) return false;
  if (/^\d$/.test(key)) return e.code === `Digit${key}`;
  if (!/^[a-z]$/i.test(key) || e.code !== `Key${key.toUpperCase()}`) return false;
  return /[^\x00-\x7f]/.test(e.key) || (NON_LATIN_PUNCTUATION[e.code] ?? "").includes(e.key);
}
