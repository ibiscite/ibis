import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const posix = { skip: process.platform === "win32" };

// A clean checkout one commit past origin/main, and an ssh that answers in the
// check-host.sh protocol from FAKE_* variables without starting anything.
function fixture(t) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "ibis-check-remote-"))), repo = join(root, "repo"), bin = join(root, "bin");
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(repo, "scripts"), { recursive: true });
  mkdirSync(bin);
  const git = (...args) => execFileSync("git", ["-C", repo, ...args], { encoding: "utf8" }).trim();
  git("init", "-q", "-b", "main");
  git("config", "user.name", "Synthetic"); git("config", "user.email", "synthetic@example.org");
  git("remote", "add", "origin", "https://example.invalid/ibis.git");
  for (const name of ["check-remote.sh", "check-host.sh", "ci-checked-head.sh"]) {
    copyFileSync(fileURLToPath(new URL(`./${name}`, import.meta.url)), join(repo, "scripts", name));
  }
  git("add", "."); git("commit", "-q", "-m", "base");
  const base = git("rev-parse", "HEAD");
  git("update-ref", "refs/remotes/origin/main", base);
  writeFileSync(join(repo, "change.txt"), "invented change\n");
  git("add", "."); git("commit", "-q", "-m", "change");
  const sha = git("rev-parse", "HEAD"), calls = join(root, "calls");
  writeFileSync(join(bin, "ssh"), `#!/usr/bin/env bash
while [ "$1" = -o ]; do shift 2; done
host=$1; shift
while [ "$1" != -- ]; do shift; done
shift
command=$1 run=$2
cat > /dev/null
printf '%s %s\\n' "$host" "$*" >> "$CALLS"
[ "$FAKE_UNREACHABLE" != 1 ] || exit 255
if [ "$command" = start ]; then echo "@@ibis-check $run started"; exit 0; fi
lines="@@ibis-check $run system \${FAKE_SYSTEM:-Linux}"
IFS=';' read -ra results <<< "$FAKE_RESULTS"
for result in "\${results[@]}"; do lines+=$'\\n'"@@ibis-check $run part \${result%%:*} \${result#*:}"; done
lines+=$'\\n'"@@ibis-check $run end"
if [ "$FAKE_DROP" = 1 ] && [ ! -f "$CALLS.dropped" ]; then
  touch "$CALLS.dropped"; printf '%s' "\${lines:0:30}"; exit 255
fi
printf '%s\\n' "$lines" | tail -c "+$(( $3 + 1 ))"
`, { mode: 0o755 });
  const records = join(git("rev-parse", "--absolute-git-dir"), "ibis-check", sha);
  const run = (system, host, parts, env = {}) => spawnSync("bash", ["scripts/check-remote.sh", system, host, sha, base, ...parts], {
    cwd: repo, encoding: "utf8",
    env: { ...process.env, ...env, CALLS: calls, PATH: `${bin}${delimiter}${process.env.PATH}` },
  });
  const sent = () => (existsSync(calls) ? readFileSync(calls, "utf8") : "");
  return { base, sha, records, run, sent, git };
}

test("passed parts are recorded and not sent again", posix, (t) => {
  const { base, records, run, sent } = fixture(t);
  const first = run("Linux", "ubu", ["identities", "lint"], { FAKE_RESULTS: "identities:pass;lint:pass" });
  assert.equal(first.status, 0, first.stdout + first.stderr);
  assert.equal(readFileSync(records, "utf8"), `${base} Linux ubu identities\n${base} Linux ubu lint\n`);
  assert.match(sent(), /^ubu start \S+ \S+ \S+ \S+ detach identities lint$/m);
  const again = run("Linux", "ubu", ["identities", "lint"]);
  assert.equal(again.status, 0, again.stdout + again.stderr);
  assert.match(again.stdout, /Already passed on Linux at this commit: lint/);
  assert.equal(sent().split("\n").filter(Boolean).length, 2, "the rerun connects to no machine");
});

test("only a record from the same system stands in for a part", posix, (t) => {
  const { base, records, run, sent } = fixture(t);
  mkdirSync(join(records, ".."), { recursive: true });
  writeFileSync(records, `${base} Darwin local lint\n${base} Windows pred lint\nffff Linux ubu lint\n${base} Linux ubu test\n`);
  const linux = run("Linux", "ubu", ["lint"], { FAKE_RESULTS: "lint:pass" });
  assert.equal(linux.status, 0, linux.stdout + linux.stderr);
  assert.match(sent(), /^ubu start .* lint$/m, "Mac, Windows and other-base records do not stand in");
  const mac = run("Darwin", "mac", ["lint", "test"], { FAKE_SYSTEM: "Darwin", FAKE_RESULTS: "test:pass" });
  assert.equal(mac.status, 0, mac.stdout + mac.stderr);
  assert.match(mac.stdout, /Already passed on Darwin at this commit: lint/);
  assert.match(sent(), /^mac start .* detach test$/m, "a Linux record does not stand in for the Mac's test");
});

test("a failure fails the run and records only what passed", posix, (t) => {
  const { base, records, run } = fixture(t);
  const result = run("Linux", "ubu", ["scripts", "test", "csl"], { FAKE_RESULTS: "scripts:pass;test:fail" });
  assert.equal(result.status, 1, result.stdout + result.stderr);
  assert.equal(readFileSync(records, "utf8"), `${base} Linux ubu scripts\n`);
});

test("a part the machine cannot run is said, not recorded and not failed", posix, (t) => {
  const { base, records, run } = fixture(t);
  const result = run("Linux", "ubu", ["brand", "lint"], { FAKE_RESULTS: "brand:missing Pandoc;lint:pass" });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.match(result.stdout, /Not checked on ubu: brand \(needs Pandoc\)/);
  assert.equal(readFileSync(records, "utf8"), `${base} Linux ubu lint\n`);
});

test("an unreachable machine is reported for the caller to run elsewhere", posix, (t) => {
  const { records, run } = fixture(t);
  const result = run("Linux", "ubu", ["lint"], { FAKE_UNREACHABLE: "1" });
  assert.equal(result.status, 3, result.stdout + result.stderr);
  assert.ok(!existsSync(records));
});

test("a machine running another system records nothing", posix, (t) => {
  const { records, run } = fixture(t);
  const result = run("Linux", "pred", ["lint"], { FAKE_SYSTEM: "MINGW64_NT-10.0-19045", FAKE_RESULTS: "lint:pass" });
  assert.equal(result.status, 1, result.stdout + result.stderr);
  assert.match(result.stdout, /pred runs Windows, not Linux/);
  assert.ok(!existsSync(records));
});

test("a dropped connection resumes the log where it stopped", posix, (t) => {
  const { base, records, run, sent } = fixture(t);
  const result = run("Linux", "ubu", ["lint"], { FAKE_DROP: "1", FAKE_RESULTS: "lint:pass" });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.match(result.stdout, /reconnecting/);
  assert.match(sent(), /^ubu follow \S+ 30$/m);
  assert.equal(readFileSync(records, "utf8"), `${base} Linux ubu lint\n`);
});

test("only a clean checkout at the given commit is sent", posix, (t) => {
  const { run, sent, git } = fixture(t);
  writeFileSync(join(git("rev-parse", "--show-toplevel"), "change.txt"), "edited\n");
  const result = run("Linux", "ubu", ["lint"]);
  assert.equal(result.status, 2, result.stdout + result.stderr);
  assert.equal(sent(), "");
});
