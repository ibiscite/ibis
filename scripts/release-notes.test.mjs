import assert from "node:assert/strict";
import { test } from "node:test";
import { changes, releaseNotes } from "./release-notes.mjs";

const generated = `:robot: I have created a release *beep* *boop*
---


## 0.1.1 (2026-10-27)


### Features

* choose Zotero group libraries in the picker ([#422](https://github.com/ibiscite/ibis/issues/422)) ([5e3239e](https://github.com/ibiscite/ibis/commit/5e3239e4fbd76d5cd4a8d83e3cfc0764ce435adf))
* add a synthetic picker states gallery ([#221](https://github.com/ibiscite/ibis/issues/221)) ([191db80](https://github.com/ibiscite/ibis/commit/191db804a45abd4113468006f96e6764dba6b46c)), closes [#220](https://github.com/ibiscite/ibis/issues/220)


### Bug Fixes

* **desktop:** explain libraries with no references ([1a2b3c4](https://github.com/ibiscite/ibis/commit/1a2b3c4d))

---
This PR was generated with [Release Please](https://github.com/googleapis/release-please).
`;

test("adds the title line, download table and verification for the tag", () => {
  const notes = releaseNotes("v0.1.1", generated);
  assert.match(notes, /^Ibis 0\.1\.1: /);
  assert.match(notes, /--predicate-type https:\/\/cyclonedx\.org\/bom/);
  assert.match(notes, /\| macOS, Intel \| \[Ibis-macOS-Intel\.dmg\]\([^)]*\) \(built and checked, but not run on an Intel Mac before release\) \|/);
  assert.match(notes, /releases\/tag\/v0\.3\.13/);
  assert.match(notes, /\*\*AI assistants:\*\* \[ibis-mcp-macOS\.mcpb\]\(https:\/\/github\.com\/ibiscite\/ibis\/releases\/download\/v0\.1\.1\/ibis-mcp-macOS\.mcpb\)/);
  assert.match(notes, /\*\*Command line:\*\* \[ibis-macOS-Apple-silicon\.tar\.gz\]\(https:\/\/github\.com\/ibiscite\/ibis\/releases\/download\/v0\.1\.1\/ibis-macOS-Apple-silicon\.tar\.gz\)/);
  assert.match(notes, /--source-ref refs\/tags\/v0\.1\.1 /);
  assert.doesNotMatch(notes, /beep|Release Please|[0-9a-f]{7}\]/);
});

test("an oversized contract report cannot push release notes over GitHub's limit", () => {
  const summary = "**Contract changes**\n\nCompared with ` v0.3.10 `. 1 added, 0 removed, 0 changed.";
  const contract = `${summary}\n\n**Added**\n\n- \`${"x".repeat(125_000)}\`\n`;
  const styles = "**Citation styles**\n\n- None\n";
  const notes = releaseNotes("v0.3.11", generated, undefined, styles, contract);
  assert.ok(notes.length <= 125_000);
  assert.ok(notes.includes(summary));
  assert.ok(notes.includes(styles.trim()));
  assert.match(notes, /scripts\/contract-compat\.mjs --base refs\/tags\/<baseline>/);
  assert.match(notes, /<summary>Verify a download<\/summary>/);

  const styleLength = 125_000 - releaseNotes("v0.3.11", generated).length - 10;
  const longStyles = "x".repeat(styleLength);
  const almostFull = releaseNotes("v0.3.11", generated, undefined, longStyles);
  assert.ok(almostFull.length <= 125_000);
  assert.equal(releaseNotes("v0.3.11", generated, undefined, longStyles, contract), almostFull);
});
