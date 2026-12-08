import { test } from "node:test";
import assert from "node:assert/strict";
import { SURFACES, isWords, literals, literalsIn, listed } from "./literal-text.mjs";

const surface = (name, extension) =>
  SURFACES.find((each) => each.name === name && each.extensions.includes(extension));

test("interface text comes from the catalogue, or is listed until it moves there", () => {
  const known = new Set(listed());
  assert.deepEqual(
    literals().filter((each) => !known.has(each)),
    [],
    "new literal interface text: add it to locales/en-US.ftl and read it from there",
  );
});

test("the list holds only literals still in the code", { todo: "prune with: node scripts/literal-text.mjs --write" }, () => {
  // Not a failure, so a lane that moves a listed literal cannot turn main red.
  const found = new Set(literals());
  assert.deepEqual(listed().filter((each) => !found.has(each)), []);
});

test("words are found, identifiers and symbols are not", () => {
  assert.ok(isWords("Find in PDF"));
  assert.ok(isWords("Check \\(document.name)…"));
  assert.ok(isWords("Zotero"));
  assert.ok(isWords("Δείτε"));
  for (const literal of ["magnifyingglass", "doc.on.doc", "picker-open", "\\(count)", "·", "https://ibiscite.org", "UTF8", "", "{0}"]) {
    assert.equal(isWords(literal), false, literal);
  }
});

test("each surface's interface calls are read", () => {
  const swift = [
    'Button("Quick Look", action: open)',
    'Text(verbatim: "Lantern gardens")',
    'Image(systemName: "magnifyingglass")',
    'Text(Words.text(.cite))',
    '.help("Close Find (Esc)")',
    'NoticeHUD.shared.show(String(localized: "Saved invented notes."))',
    'static let title: LocalizedStringResource = "Search References"',
    'DispatchQueue(label: "Invented queue")',
  ].join("\n");
  assert.deepEqual(literalsIn("A.swift", swift, surface("macos", ".swift")), [
    "A.swift: Quick Look",
    "A.swift: Saved invented notes.",
    "A.swift: Search References",
    "A.swift: Close Find (Esc)",
  ]);
  const xaml = '<TextBox PlaceholderText="Search references" Text="{x:Bind Query}" x:Name="Search" />';
  assert.deepEqual(literalsIn("A.xaml", xaml, surface("windows", ".xaml")), ["A.xaml: Search references"]);
  const rust = 'button.set_label("Open Ibis");\n#[cfg(test)]\nmod tests {\n    fn t() { button.set_label("Invented"); }\n}\n';
  assert.deepEqual(literalsIn("a.rs", rust, surface("linux", ".rs")), ["a.rs: Open Ibis"]);
  const pane = 'const words = {\n  cite: "Cite", id: "picker-open",\n  kept: (count) => `${count} kept as edited`,\n};\nthrow new Error("Word did not keep it.");\n';
  assert.deepEqual(literalsIn("a.mjs", pane, surface("word", ".mjs")), [
    "a.mjs: Cite",
    "a.mjs: ${count} kept as edited",
    "a.mjs: Word did not keep it.",
  ]);
});
