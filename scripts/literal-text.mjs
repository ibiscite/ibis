// Interface text a person reads comes from the one catalogue,
// `locales/en-US.ftl` (decisions 0035 and 0058). This finds words written
// straight into the shells' and add-ins' interface calls, so a translation can
// never miss them. Text that is still literal today is listed in
// `literal-text.json` until it moves to the catalogue: the test fails on new
// literal text. Prune moved ones with `node scripts/literal-text.mjs --write`.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const root = new URL("..", import.meta.url).pathname;

/** A double-quoted literal, its escapes kept. */
const QUOTED = String.raw`"((?:[^"\\\n]|\\.)*)"`;

/** A JavaScript template literal, its `${…}` kept. */
const TEMPLATE = "`((?:[^`\\\\]|\\\\.)*)`";

/** Interface calls whose first quoted argument a person reads, per surface. */
export const SURFACES = [
  {
    name: "macos",
    folder: "native/macos/Sources",
    extensions: [".swift"],
    // Generated from the catalogue.
    skip: ["PickerWords.swift", "EngineContract.swift", "SettingsDeclaration.swift", "LayoutTokens.swift"],
    calls: [
      String.raw`\b(?:Text|Button|Label|Toggle|Section|Menu|Picker|LabeledContent|TextField|SecureField|Link|DisclosureGroup)\(\s*`,
      // Apple's own string tables are a second source the catalogue cannot see.
      String.raw`\bString\(\s*localized:\s*`,
      String.raw`:\s*(?:LocalizedStringResource|IntentDescription)\s*=\s*`,
      String.raw`\bIntentDescription\(\s*`,
      String.raw`\.(?:help|accessibilityLabel|accessibilityHint|navigationTitle|confirmationDialog|alert)\(\s*`,
      String.raw`\b(?:prompt|title|shortTitle|message|subtitle):\s*(?:Text\()?`,
      String.raw`\bsetAccessibilityLabel\(\s*`,
      String.raw`\.(?:messageText|informativeText|placeholderString|toolTip|stringValue|title)\s*=\s*`,
      String.raw`\bNSMenuItem\(\s*title:\s*`,
      String.raw`\baddButton\(\s*withTitle:\s*`,
    ],
  },
  {
    name: "windows",
    folder: "native/windows",
    extensions: [".xaml"],
    calls: [
      String.raw`\b(?:Text|Content|Header|PlaceholderText|Title|Description|AutomationProperties\.Name|AutomationProperties\.HelpText|ToolTipService\.ToolTip|Label|OnContent|OffContent)=`,
    ],
  },
  {
    name: "windows",
    folder: "native/windows",
    extensions: [".cs"],
    skip: [".g.cs"],
    skipFolders: ["ContractTests", "Probe", "obj", "bin"],
    calls: [
      String.raw`\b(?:Text|Content|Header|PlaceholderText|Title|Description|Message|CloseButtonText|PrimaryButtonText|SecondaryButtonText)\s*=\s*`,
      String.raw`\bAutomationProperties\.Set(?:Name|HelpText)\([^,]+,\s*`,
      String.raw`\bToolTipService\.SetToolTip\([^,]+,\s*`,
    ],
  },
  {
    name: "linux",
    folder: "native/linux/src",
    extensions: [".rs"],
    calls: [
      String.raw`\.(?:label|title|tooltip_text|placeholder_text|subtitle|description|heading|body|text)\(\s*(?:Some\()?\s*`,
      String.raw`\.set_(?:label|title|tooltip_text|placeholder_text|subtitle|description|heading|body|text|markup)\(\s*(?:Some\()?\s*`,
      String.raw`\b(?:Label|Button|CheckButton|MenuButton)::(?:new|with_label)\(\s*(?:Some\()?\s*`,
      String.raw`\bmenu_item_with_key\(\s*`,
    ],
  },
  {
    name: "word",
    folder: "plugins/word",
    extensions: [".mjs", ".html"],
    skip: [".test.mjs"],
    skipFolders: ["vendor"],
    // The pane's own word table: every literal in it.
    tables: [String.raw`^const words = \{$`],
    calls: [
      String.raw`\bnew Error\(\s*`,
      String.raw`\b(?:aria-label|title|placeholder)=`,
    ],
  },
  {
    name: "obsidian",
    folder: "plugins/obsidian",
    extensions: [".js"],
    skip: [".test.mjs"],
    calls: [
      String.raw`\bnew (?:Notice|Error)\(\s*`,
      String.raw`\.(?:setName|setDesc|setButtonText|setPlaceholder|setTooltip|setText|setTitle)\(\s*`,
      String.raw`\b(?:name|text|placeholder|title|"aria-label"):\s*`,
      String.raw`\.setAttr\??\.?\(\s*"aria-label",\s*`,
      String.raw`\bemptyStateText\s*=\s*`,
      // The plugin's own helpers that put their text on screen.
      String.raw`\b(?:button|field|toggle)\(\s*(?:"[^"]*",\s*)?`,
      // Sentences kept as constants, and the second branch of a choice.
      String.raw`^const [A-Z_]+ =\s*`,
      String.raw`\?\s*(?:"(?:[^"\\\n]|\\.)*"|\`[^\`]*\`)\s*:\s*`,
      String.raw`\?\s*`,
    ],
    // Not words to translate: example paths, the default folder and note,
    // a product's name, an identifier's prefix and a reason the plugin catches.
    keep: [
      String.raw`^/path/to/references\.bib$`, String.raw`^Templates/Reference\.md$`, String.raw`^References$`,
      String.raw`^---\ncitekey:`, String.raw`^Zotero$`, String.raw`^doi:\$\{`, String.raw`^ibis serve stopped$`,
    ],
  },
];

/** Whether a literal is words a person reads: letters left once
 * interpolations, escapes and format placeholders are taken out, and not an
 * identifier, path, key name, SF Symbol or URL. */
export function isWords(literal) {
  const text = literal
    .replace(/\\\([^)]*\)/g, " ")
    .replace(/\$\{[^}]*\}/g, " ")
    .replace(/\{[^}]*\}/g, " ")
    .replace(/\\./g, " ")
    .trim();
  if (!/\p{L}/u.test(text)) return false;
  if (/^[a-z][A-Za-z0-9]*$/.test(text)) return false; // anIdentifier
  if (/^[a-z0-9]+(?:[._:/-][A-Za-z0-9]+)+$/.test(text)) return false; // kebab-id, dotted.symbol, path/name
  if (/^[A-Z0-9_]+$/.test(text)) return false; // CONSTANT
  if (/^(?:https?|mailto|file|x-apple|ms-settings|zotero):/.test(text)) return false;
  if (/^[#.@]?[a-z][\w-]*(?:\s+[#.]?[a-z][\w-]*)*$/.test(text) && !/\s/.test(text)) return false;
  return true;
}

/** A Rust file without its test module, which no one reads on screen. */
function withoutTests(path, source) {
  if (!path.endsWith(".rs")) return source;
  const at = source.search(/^#\[cfg\(test\)\]\s*\n\s*mod \w+/m);
  return at < 0 ? source : source.slice(0, at);
}

function* files(folder, surface) {
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) {
      if (!(surface.skipFolders ?? []).includes(name)) yield* files(path, surface);
    } else if (
      surface.extensions.some((extension) => name.endsWith(extension)) &&
      !(surface.skip ?? []).some((skip) => name.endsWith(skip))
    ) {
      yield path;
    }
  }
}

/** Every literal interface text in one source file, as `path: text`. */
export function literalsIn(path, source, surface) {
  const found = [];
  const kept = (surface.keep ?? []).map((pattern) => new RegExp(pattern));
  const isText = (literal) => isWords(literal) && !kept.some((pattern) => pattern.test(literal));
  const body = withoutTests(path, source);
  const quote = path.endsWith(".xaml") || path.endsWith(".html") ? `"([^"{]*)"`
    : path.endsWith(".js") ? `(?:${QUOTED}|${TEMPLATE})` : QUOTED;
  for (const table of surface.tables ?? []) {
    for (const start of body.matchAll(new RegExp(table, "gm"))) {
      const end = body.indexOf("\n};", start.index);
      const block = body.slice(start.index + start[0].length, end < 0 ? undefined : end);
      for (const match of block.matchAll(new RegExp(`${QUOTED}|${TEMPLATE}`, "g"))) {
        const literal = match[1] ?? match[2];
        if (isText(literal)) found.push(`${path}: ${literal}`);
      }
    }
  }
  for (const call of surface.calls) {
    const pattern = new RegExp(`${call}${quote}`, "gm");
    for (const match of body.matchAll(pattern)) {
      const literal = match[1] ?? match[2];
      if (isText(literal)) found.push(`${path}: ${literal}`);
    }
  }
  return found;
}

/** Every literal interface text across the surfaces, sorted and unique. */
export function literals(read = (path) => readFileSync(path, "utf8")) {
  const found = new Set();
  for (const surface of SURFACES) {
    for (const path of files(join(root, surface.folder), surface)) {
      const name = relative(root, path);
      for (const each of literalsIn(name, read(path), surface)) found.add(each);
    }
  }
  return [...found].sort();
}

/** The literals still waiting to move to the catalogue. */
export function listed() {
  return JSON.parse(readFileSync(new URL("literal-text.json", import.meta.url), "utf8"));
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const all = literals();
  if (process.argv.includes("--write")) {
    const { writeFileSync } = await import("node:fs");
    writeFileSync(new URL("literal-text.json", import.meta.url), `${JSON.stringify(all, null, 2)}\n`);
  }
  const counts = {};
  for (const each of all) {
    const surface = SURFACES.find((surface) => each.startsWith(surface.folder))?.name ?? "other";
    counts[surface] = (counts[surface] ?? 0) + 1;
  }
  console.log(JSON.stringify(counts));
  if (process.argv.includes("--list")) console.log(all.join("\n"));
}
