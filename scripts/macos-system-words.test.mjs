import assert from "node:assert/strict";
import { test } from "node:test";
import { named, plistProblems, problems, sourceIds } from "./macos-system-words.mjs";

// Invented metadata in the shape appintentsmetadataprocessor writes.
const metadata = {
  actions: {
    ShelveIntent: {
      title: { alternatives: [], defaultValue: "Shelve Book", key: "intent-shelve" },
      actionConfiguration: { actionSummary: { wrapper: { summaryString: { formatString: "Shelve ${book}", parameterIdentifiers: ["book"] } } } },
    },
  },
  autoShortcuts: [{ phrases: [{ alternatives: [], key: "Shelve with ${applicationName}" }] }],
};

test("the metadata names keyed strings, summaries and phrases", () => {
  assert.deepEqual([...named(metadata)], [
    ["intent-shelve", "Shelve Book"],
    ["Shelve ${book}", undefined],
    ["Shelve with ${applicationName}", undefined],
  ]);
});

test("every named string has its English, and every word is used", () => {
  const english = {
    Localizable: { "intent-shelve": "Shelve Book", "Shelve ${book}": "Shelve ${book}", "intent-lamp": "Lamp" },
    AppShortcuts: { "Shelve with ${applicationName}": "Shelve with ${applicationName}" },
  };
  const ids = sourceIds(['Text(LocalizedStringResource("intent-lamp", defaultValue: "Lamp"))']);
  assert.deepEqual(problems(english, named(metadata), ids), []);
  assert.deepEqual(problems({ ...english, Localizable: { ...english.Localizable, "intent-shelve": "Shelve" } }, named(metadata), ids), [
    'intent-shelve defaults to "Shelve Book" but the catalogue says "Shelve"',
  ]);
  assert.deepEqual(problems(english, named(metadata), new Set(["intent-gone"])), [
    "no words for intent-gone, which the Swift source names",
    '"intent-lamp" is not used',
  ]);
  assert.deepEqual(problems({ Localizable: {}, AppShortcuts: {} }, new Map([["Shelve ${book}", undefined]]), new Set()), [
    'no words for "Shelve ${book}"',
  ]);
});

test("the Info.plist's English is the catalogue's, service for service", () => {
  const english = {
    InfoPlist: { NSCameraUsageDescription: "Ibis scans a barcode." },
    ServicesMenu: { "Shelve with Ibis": "Shelve with Ibis" },
  };
  const info = {
    NSCameraUsageDescription: "Ibis scans a barcode.",
    NSServices: [{ NSMenuItem: { default: "Shelve with Ibis" } }],
  };
  assert.deepEqual(plistProblems(english, info), []);
  assert.deepEqual(
    plistProblems(english, { NSCameraUsageDescription: "Ibis reads a barcode.", NSServices: [{ NSMenuItem: { default: "Lend with Ibis" } }] }),
    [
      'Info.plist NSCameraUsageDescription says "Ibis reads a barcode." but the catalogue says "Ibis scans a barcode."',
      'no words for the service "Lend with Ibis"',
      'the service "Shelve with Ibis" is not in Info.plist',
    ],
  );
});
