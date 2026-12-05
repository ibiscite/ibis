import assert from "node:assert/strict";
import test from "node:test";
import { lint } from "./pr-lint.mjs";
import { baseline, changedStyles, compareSweeps, pinTitle, pullRequestBody, readSweep, report, styleNotes } from "./style-sweep.mjs";

const output = (text) => ({ citations: [text], bibliography: `${text}.` });
const sweep = (entries) => new Map(Object.entries(entries));

test("only a changed output counts as changed, and it is named", () => {
  const previous = sweep({ same: output("x"), moved: output("x"), gone: output("x") });
  const next = sweep({ same: output("x"), moved: output("y"), fresh: output("z") });
  const result = compareSweeps(previous, next, []);
  assert.deepEqual(result.changed, ["moved"]);
  assert.deepEqual(result.removed, ["gone"]);
  assert.deepEqual(result.added, ["fresh"]);
  const text = report(result, previous, next);
  assert.match(text, /Output changed in 1 style\./);
  assert.match(text, /- x\n\+ y/);
});

test("a refusal is not a failure, but an unlisted failure is new", () => {
  const broken = { citations: [{ failed: "formatter unavailable" }], bibliography: "x" };
  const refused = { citations: [{ refused: true }], bibliography: "x" };
  const next = sweep({ broken, known: broken, refused });
  const result = compareSweeps(new Map(), next, ["known"]);
  assert.deepEqual(result.failures, ["broken", "known"]);
  assert.deepEqual(result.newFailures, ["broken"]);
});

test("upstream text cannot close the diff's code block or start an unprefixed line", () => {
  const previous = sweep({ tricky: output("x") });
  const next = sweep({ tricky: { citations: ["line one\n```\n# Injected heading"], bibliography: "x." } });
  const text = report(compareSweeps(previous, next, []), previous, next);
  assert.match(text, /\n````diff\n/);
  assert.match(text, /\n\+ line one\n\+ ```\n\+ # Injected heading\n````\n/);
});


test("a release compares with the last published release, never a failed tag", () => {
  const published = ["v0.3.1", "v0.2.10", "v0.3.0", "nightly", "stable", "v0.10.0"];
  assert.equal(baseline("v0.3.3", published), "v0.3.1", "v0.3.2 was tagged but never published");
  assert.equal(baseline("v0.11.0", published), "v0.10.0");
  assert.equal(baseline("v0.2.0", published), null);
  assert.equal(baseline("nightly", published), null);
});
