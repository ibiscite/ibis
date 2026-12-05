import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("./ci-advisories.sh", import.meta.url));
const posix = { skip: process.platform === "win32" };

function fixture(t) {
  const cwd = mkdtempSync(join(tmpdir(), "ibis-ci-advisories-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  writeFileSync(join(cwd, "git"), '#!/bin/sh\nprintf "%s\\n" "$*" >> "$CALLS"\n[ "$DIFF_STATUS" = 0 ] || exit "$DIFF_STATUS"\nprintf "%s" "$FILES"\n', { mode: 0o755 });
  writeFileSync(join(cwd, "gh"), `#!/bin/sh
printf '%s\\n' "$*" >> "$CALLS"
[ "$GH_STATUS" = 0 ] || exit "$GH_STATUS"
if [ "$2" = list ]; then printf '%s' "$ISSUE"; fi
while [ "$#" -gt 0 ]; do
  if [ "$1" = --body-file ]; then cat "$2" > "$BODY"; break; fi
  shift
done
`, { mode: 0o755 });
  return (mode, overrides = {}) => {
    const calls = join(cwd, "calls"), body = join(cwd, "body");
    writeFileSync(calls, ""); writeFileSync(body, "");
    const result = spawnSync("bash", [script, mode], {
      cwd, encoding: "utf8", timeout: 5000,
      env: { ...process.env, PATH: `${cwd}${delimiter}${process.env.PATH}`, CALLS: calls, BODY: body, DIFF_STATUS: "0", GH_STATUS: "0", ISSUE: "", FILES: "", EVENT: "push", BASE_SHA: "a".repeat(40), HEAD_SHA: "b".repeat(40), REF: "refs/heads/main", SCHEDULE: "", OUTCOME: "failure", BLOCKING: "false", GITHUB_REPOSITORY: "example/ibis", RUN_URL: "https://github.com/example/ibis/actions/runs/7", ...overrides },
    });
    return { ...result, calls: readFileSync(calls, "utf8"), body: readFileSync(body, "utf8") };
  };
}

test("only dependency changes block pull request and main advisory failures; unreadable ranges enforce the policy", posix, (t) => {
  const run = fixture(t);
  for (const event of ["push", "pull_request", "merge_group"]) {
    assert.equal(run("policy", { EVENT: event }).stdout, "blocking=false\n");
    for (const file of ["Cargo.toml", "Cargo.lock", "deny.toml", "crates/example/Cargo.toml"]) {
      assert.equal(run("policy", { EVENT: event, FILES: file }).stdout, "blocking=true\n");
    }
    const failed = run("policy", { EVENT: event, DIFF_STATUS: "128" });
    assert.equal(failed.stdout, "blocking=true\n");
    assert.match(failed.stderr, /::warning::/);
    assert.equal(run("policy", { EVENT: event, BASE_SHA: "" }).stdout, "blocking=true\n");
    assert.match(run("policy", { EVENT: event }).calls, /a{40}\.\.b{40}/);
  }
});

test("tags, release publication and weekly checks enforce advisories while ordinary main builds report", posix, (t) => {
  const run = fixture(t);
  for (const env of [{ EVENT: "push", REF: "refs/tags/v0.4.0" }, { EVENT: "release" }, { EVENT: "schedule", SCHEDULE: "43 5 * * 1" }]) {
    assert.equal(run("policy", env).stdout, "blocking=true\n");
  }
  for (const event of ["push", "workflow_dispatch", "schedule"]) assert.equal(run("policy", { EVENT: event, REF: "refs/heads/main" }).stdout, "blocking=false\n");
});

test("an unrelated advisory failure annotates a warning and succeeds; blocking checks still fail", posix, (t) => {
  const run = fixture(t);
  const warning = run("report");
  assert.equal(warning.status, 0, warning.stderr);
  assert.match(warning.stdout, /::warning::/);
  assert.equal(warning.calls, "");
  assert.equal(run("report", { BLOCKING: "true" }).status, 1);
  assert.equal(run("report", { OUTCOME: "" }).status, 1);
  assert.equal(run("report", { OUTCOME: "success", BLOCKING: "true" }).calls, "");
});
