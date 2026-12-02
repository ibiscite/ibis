import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const sha = "a".repeat(40), baseSha = "c".repeat(40), posix = { skip: process.platform === "win32" };
function fixture(t) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "ibis-land-"))), bin = join(root, "bin"), calls = join(root, "calls");
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const path of ["bin", "scripts", "checkout/scripts"]) mkdirSync(join(root, path), { recursive: true });
  copyFileSync(fileURLToPath(new URL("./pr-lint.mjs", import.meta.url)), join(root, "scripts/pr-lint.mjs"));
  copyFileSync(fileURLToPath(new URL("./pr-lint.mjs", import.meta.url)), join(root, "checkout/scripts/pr-lint.mjs"));
  writeFileSync(join(root, "supplied-body"), "Caller supplied body.\n");
  writeFileSync(join(root, "checkout/scripts/check.sh"), `printf 'check %s\\n' "$*" >> "$CALLS"
printf 'incremental %s\\n' "$CARGO_INCREMENTAL" >> "$CALLS"
if [ "$MOVE_HEAD" = 1 ]; then touch "$ROOT/changed"; fi
[ "$FAIL_CHECK" != check ]
`);
  for (const [name, body] of Object.entries({
    git: `if [ "$1" = -C ]; then shift 2; fi
    case "$1" in
      rev-parse) case "$2" in --abbrev-ref) echo "$BRANCH";; --show-toplevel) echo "$ROOT/checkout";; --git-path) echo "$ROOT/checked-head";; *) if [ -f "$ROOT/changed" ]; then echo bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; else echo "$SHA"; fi;; esac;;
      symbolic-ref) echo "refs/heads/$BRANCH";;
      merge-base) if [ -n "$BASE_SHA" ]; then echo "$BASE_SHA"; else echo "${baseSha}"; fi;;
      status) [ "$STATUS_ERROR" = 0 ] || exit "$STATUS_ERROR"; if [ "$DIRTY" = 1 ]; then echo ' M synthetic'; fi;;
      rev-list) echo "$SHA";;
      show) if [ "$3" = --format=%s ]; then echo 'ci: simplify the pipeline'; else printf 'Synthetic change.\\n\\nCloses #7\\n\\nSigned-off-by: Synthetic <synthetic@example.org>\\nAssisted-by: Codex\\n'; fi;;
      interpret-trailers) exec /usr/bin/git "$@";;
      log) printf 'Signed-off-by: Synthetic <synthetic@example.org>\\nAssisted-by: Codex\\n';;
      show-ref) [ "$BRANCH_EXISTS" = 1 ];;
      worktree) case "$2" in
        list) printf 'worktree %s\\0branch refs/heads/main\\0\\0worktree %s\\0branch refs/heads/%s\\0\\0' "$ROOT/checkout" "$ROOT/checkout/.worktrees/fix-shelf" "\${REGISTERED_BRANCH:-fix-shelf}";;
        add) mkdir -p "$5";;
        move) mv -- "$4" "$5";;
        remove) rm -rf "$4";;
      esac;;
      push) exit "$PUSH_STATUS";;
      diff) printf '%s\\0' "$CHANGED_PATHS";;
      ls-remote) [ -n "$PUBLISHED_SHA" ] || exit 2; printf '%s\\trefs/heads/%s\\n' "$PUBLISHED_SHA" "$BRANCH";;
    esac`,
    sleep: `exit 0`,
    cargo: `[ "$*" != "$FAIL_CHECK" ]`,
    pnpm: `[ "$*" != "$FAIL_CHECK" ]`,
    node: `case "$1" in
      *pr-lint.mjs) exec "$REAL_NODE" "$@";;
    esac
    [ "$*" != "$FAIL_CHECK" ]`,
    gh: `case "$1 $2" in
      'api user') echo "$GH_ACTOR";;
      'repo view') echo example/ibis;;
      'api repos/example/ibis/actions/workflows/ci.yml/runs?branch=main&event=push&status=completed&per_page=1') case "$MAIN_CI" in failure) echo https://example.invalid/actions/runs/9;; error) exit 1;; esac;;
      'pr list') if [[ "$*" == *'--state merged'* ]]; then [ "$MERGED" = 0 ] || echo "$SHA"; elif [ "$HAS_PR" = 1 ]; then printf '42\\t%s\\t%s\\t%s\\n' "$AUTHOR" "$FORK" "$DRAFT"; fi;;
      'pr view') case "$*" in *--json\\ title*) echo "$PR_TITLE";; *--json\\ body*) printf 'Reviewed body.\\n\\n## Handoff\\nExisting instructions.\\n';; *--json\\ headRefOid*) if [ -n "$STALE_PR_SHA" ] && [ ! -f "$ROOT/stale-pr-head" ]; then touch "$ROOT/stale-pr-head"; echo "$STALE_PR_SHA"; else echo "$PR_SHA"; fi;; *--json\\ comments*) echo "$REVIEW_COMMENT";; *) echo https://example.invalid/pull/42;; esac;;
      'pr create'|'pr edit') while [ "$#" -gt 0 ]; do if [ "$1" = --body-file ]; then cp "$2" "$ROOT/body"; fi; shift; done; echo https://example.invalid/pull/42;;
      'pr ready') exit "$READY_STATUS";;
      'pr merge') while [ "$#" -gt 0 ]; do if [ "$1" = --body-file ]; then cp "$2" "$ROOT/merge-body"; fi; shift; done; exit "$MERGE_STATUS";;
    esac`,
  })) writeFileSync(join(bin, name), `#!/usr/bin/env bash\nprintf '${name} %s\\n' "$*" >> "$CALLS"\n${body}\n`, { mode: 0o755 });
  return (overrides = {}, args = []) => {
    for (const path of ["changed", "body", "merge-body", "stale-pr-head", "checked-head"]) rmSync(join(root, path), { force: true });
    if (overrides.CHECKED_GATE) writeFileSync(join(root, "checked-head"), overrides.CHECKED_GATE);
    writeFileSync(calls, "");
    const result = spawnSync("bash", [fileURLToPath(new URL("./land.sh", import.meta.url)), ...args], { cwd: root, encoding: "utf8", timeout: 15000,
      env: { ...process.env, PATH: `${bin}${delimiter}${process.env.PATH}`, ROOT: root, CALLS: calls, REAL_NODE: process.execPath, BRANCH: "ci/synthetic", BRANCH_EXISTS: "1", SHA: sha, PR_SHA: sha, STALE_PR_SHA: "", PUBLISHED_SHA: sha, PR_TITLE: "fix: preserve the reviewed title", DIRTY: "0", MOVE_HEAD: "0", STATUS_ERROR: "0", GH_ACTOR: "diyanko", PUSH_STATUS: "0", HAS_PR: "1", MERGED: "1", AUTHOR: "diyanko", FORK: "false", DRAFT: "false", READY_STATUS: "0", MERGE_STATUS: "0", FAIL_CHECK: "", MAIN_CI: "success", ...overrides } });
    let body = ""; try { body = readFileSync(join(root, "body"), "utf8"); } catch {}
    let mergeBody = ""; try { mergeBody = readFileSync(join(root, "merge-body"), "utf8"); } catch {}
    return { ...result, calls: readFileSync(calls, "utf8"), body, mergeBody };
  };
}

test("CI's local checks precede push and a new PR requests hosted auto-merge", posix, (t) => {
  const result = fixture(t)({ HAS_PR: "0" });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.ok(result.calls.includes("check \n"), result.calls);
  assert.ok(result.calls.indexOf("check \n") < result.calls.indexOf("git push"));
  assert.match(result.calls, new RegExp(`git push -q -u origin ${sha}:refs/heads/ci/synthetic`));
  assert.match(result.calls, new RegExp(`gh pr merge .*--auto --squash --body-file .* --match-head-commit ${sha}`));
  assert.doesNotMatch(result.calls, /ssh |statuses\/|--admin|--delete-branch|cargo (clippy|test|deny)|vitest|pnpm .* install/);
  assert.match(result.body, /Synthetic change\.[\s\S]*Closes #7/);
  assert.match(result.mergeBody, /Signed-off-by: Synthetic <synthetic@example.org>\nAssisted-by: Codex/);
  assert.equal(result.mergeBody.match(/Signed-off-by:/g).length, 1);
  assert.match(result.stdout, /Auto-merge requested/);
});

test("local landing disables incremental output unless explicitly enabled", posix, (t) => {
  const run = fixture(t);
  for (const [requested, expected] of [["", 0], ["0", 0], ["1", 1]]) {
    const result = run({ CARGO_INCREMENTAL: requested });
    assert.equal(result.status, 0, result.stdout + result.stderr);
    assert.match(result.calls, new RegExp(`^incremental ${expected}$`, "m"));
  }
});

test("invalid titles fail before checks or push start", posix, (t) => {
  const run = fixture(t);
  for (const [env, args] of [[{ PR_TITLE: `fix: ${"a".repeat(68)}` }, []], [{ HAS_PR: "0" }, ["--title", `fix: ${"a".repeat(68)}`]]]) {
    const result = run(env, args);
    assert.notEqual(result.status, 0);
    assert.match(result.stdout, /73 characters/);
    assert.doesNotMatch(result.calls, /cargo |git push/);
  }
});

test("start claims a branch in a worktree and end removes only a clean merged head", posix, (t) => {
  const run = fixture(t);
  const started = run({}, ["start", "fix-shelf", "7"]);
  assert.equal(started.status, 0, started.stdout + started.stderr);
  assert.match(started.calls, /worktree add -b fix-shelf .*\/checkout\/\.worktrees\/fix-shelf origin\/main/);
  assert.doesNotMatch(started.calls, /pnpm/);
  assert.match(started.calls, /commit --allow-empty -s -m chore: fix shelf/);
  assert.match(started.calls, /pr create --draft .*--title chore: fix shelf --body Closes #7/);
  for (const env of [{ DIRTY: "1" }, { MERGED: "0" }, { BRANCH: "other" }]) {
    const result = run({ BRANCH: "fix-shelf", ...env }, ["end", "fix-shelf"]);
    assert.notEqual(result.status, 0);
    assert.doesNotMatch(result.calls, /worktree move|worktree remove|update-ref/);
  }
  const ended = run({ BRANCH: "fix-shelf" }, ["end", "fix-shelf"]);
  assert.equal(ended.status, 0, ended.stdout + ended.stderr);
  assert.match(ended.calls, /worktree remove -- .*\/checkout\/\.worktrees\/\.retire-fix-shelf\.[^/]+\/checkout/);
  assert.match(ended.calls, new RegExp(`update-ref --no-deref -d refs/heads/fix-shelf ${sha}`));
  assert.equal(run({}, ["start", "fix-shelf"]).status, 0);
  const alreadyDeleted = run({ BRANCH: "main", REGISTERED_BRANCH: "main", BRANCH_EXISTS: "0" }, ["end", "fix-shelf"]);
  assert.equal(alreadyDeleted.status, 0, alreadyDeleted.stdout + alreadyDeleted.stderr);
  assert.doesNotMatch(alreadyDeleted.calls, /update-ref/);
  assert.notEqual(run({}, ["start", "../bad"]).status, 0);
});

test("bulk cleanup retires exact merged heads in registered worktrees and preserves local data", posix, (t) => {
  const root = mkdtempSync(join(tmpdir(), "ibis land "));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const primary = join(root, "checkout"), managed = join(primary, ".worktrees"), bin = join(root, "bin");
  for (const path of [primary, managed, bin]) mkdirSync(path);
  const git = (path, ...args) => execFileSync("git", [
    "-C", path, "-c", "user.name=Synthetic", "-c", "user.email=synthetic@example.org", "-c", "commit.gpgsign=false", ...args,
  ], { encoding: "utf8" });
  git(primary, "init", "-q", "-b", "main");
  writeFileSync(join(primary, ".gitignore"), "/.local/\n/target/\n/.worktrees/\n");
  git(primary, "add", ".gitignore");
  git(primary, "commit", "-qm", "synthetic base");
  const paths = Object.fromEntries(
    ["merged", "also-merged", "stale", "dirty", "private", "locked", "paused", "racing-data", "advanced", "parent", "late-single", "late-bulk", "reused-single", "reused-bulk", "failed-removal"].map((name) => [name, join(managed, name)]),
  );
  paths.external = join(root, "agent host", "unnamed-directory");
  paths["host/renamed"] = join(root, "agent host", "by branch");
  paths["external-dirty"] = join(root, "agent host", "working changes");
  paths.nested = join(managed, "other", "nested");
  for (const [name, path] of Object.entries(paths)) git(primary, "worktree", "add", "-qb", name, path);
  const detached = join(root, "agent host", "detached");
  git(primary, "worktree", "add", "-q", "--detach", detached, "main");
  const unrelated = join(managed, "host", "missing");
  git(primary, "worktree", "add", "-qf", unrelated, "main");
  const externalMain = join(root, "agent host", "retired");
  git(primary, "worktree", "add", "-qf", externalMain, "main");
  mkdirSync(join(externalMain, "target"));
  writeFileSync(join(externalMain, "target/record"), "ignored local work");
  symlinkSync(externalMain, join(managed, "retired"), "dir");
  const duplicate = join(root, "agent host", "duplicate");
  git(primary, "worktree", "add", "-qf", duplicate, "locked");
  // On a case-insensitive filesystem Git can retain the alias in the registration.
  const alias = join(managed, "PARENT");
  const insensitive = existsSync(alias);
  paths.child = join(insensitive ? alias : paths.parent, "target", "linked");
  git(primary, "worktree", "add", "-qb", "child", paths.child);
  if (insensitive) assert.match(git(primary, "worktree", "list", "--porcelain"), /\.worktrees\/PARENT\/target\/linked/);
  mkdirSync(join(paths.child, ".local"));
  writeFileSync(join(paths.child, ".local/record"), "nested private data");
  assert.equal(git(paths.parent, "status", "--porcelain"), "");
  const merged = git(primary, "rev-parse", "HEAD").trim();
  git(paths.stale, "commit", "--allow-empty", "-qm", "unpublished change");
  const advanced = git(paths.stale, "rev-parse", "HEAD").trim();
  git(paths.paused, "merge", "-q", "--no-commit", "--no-ff", "stale");
  assert.equal(git(paths.paused, "status", "--porcelain"), "");
  git(primary, "worktree", "lock", "--reason", "synthetic", paths.locked);
  writeFileSync(join(paths.dirty, "untracked"), "local work");
  writeFileSync(join(paths["external-dirty"], "untracked"), "local work outside the managed folder");
  mkdirSync(join(paths.private, ".local"));
  writeFileSync(join(paths.private, ".local/private"), "invented private data");
  symlinkSync(paths["external-dirty"], join(managed, "alias"), "dir");
  mkdirSync(join(managed, "unregistered"));
  // Managed worktrees sit inside the primary checkout without showing in its status.
  assert.equal(git(primary, "status", "--porcelain", "--untracked-files=all"), "");

  writeFileSync(join(bin, "gh"), `#!/usr/bin/env bash
    set -e
    while [ "$#" -gt 0 ]; do
      if [ "$1" = --head ]; then
        case "$2" in
          host/missing|retired) echo "$ADVANCED_SHA"; exit 0;;
          late-single|late-bulk)
            child="$MANAGED/$2/target/child"
            if [ ! -e "$child/.git" ]; then
              "$REAL_GIT" -C "$PRIMARY" worktree add -qb "$2-child" "$child"
              mkdir "$child/.local"
              printf 'late child data' > "$child/.local/record"
            fi
            ;;
        esac
      fi
      if [ "$1" = --jq ] && [[ "$2" == *"$MERGED_SHA"* ]]; then echo "$MERGED_SHA"; fi
      shift
    done
  `, { mode: 0o755 });
  writeFileSync(join(bin, "rmdir"), `#!/usr/bin/env bash
    case "$1" in
      */.retire-racing-data.*/checkout)
        mkdir "$1/.local"
        printf 'late local data' > "$1/.local/record"
        ;;
    esac
    exec /bin/rmdir "$@"
  `, { mode: 0o755 });
  writeFileSync(join(bin, "git"), `#!/usr/bin/env bash
    if [ "$1:$2" = worktree:remove ] && [[ "$4" == */.retire-failed-removal.*/checkout ]]; then exit 77; fi
    if [ "$1" = update-ref ]; then
      case "$4" in
        refs/heads/advanced) "$REAL_GIT" update-ref refs/heads/advanced "$ADVANCED_SHA";;
        refs/heads/reused-single|refs/heads/reused-bulk)
          branch=\${4#refs/heads/}
          printf '%s\\n' "$branch" >> "$ATTEMPTS"
          "$REAL_GIT" -C "$PRIMARY" worktree prune --expire=now
          "$REAL_GIT" -C "$PRIMARY" worktree add -q "$MANAGED/second-$branch" "$branch"
          ;;
      esac
    fi
    exec "$REAL_GIT" "$@"
  `, { mode: 0o755 });
  const script = fileURLToPath(new URL("./land.sh", import.meta.url));
  const end = (name, cwd) => spawnSync("bash", [script, "end", name], {
    cwd, encoding: "utf8", timeout: 15000,
    env: {
      ...process.env, PATH: `${bin}${delimiter}${process.env.PATH}`, MERGED_SHA: merged, ADVANCED_SHA: advanced,
      MANAGED: managed, PRIMARY: primary, ATTEMPTS: join(root, "branch-attempts"),
      REAL_GIT: execFileSync("bash", ["-c", "command -v git"], { encoding: "utf8" }).trim(),
    },
  });
  const single = end("parent", primary);
  assert.equal(single.status, 1, single.stdout + single.stderr);
  assert.match(single.stderr, /Preserving parent because it contains a registered worktree/);
  const late = end("late-single", primary);
  assert.equal(late.status, 1, late.stdout + late.stderr);
  assert.match(late.stderr, /Preserving late-single because it contains a nested checkout/);
  const reused = end("reused-single", primary);
  assert.equal(reused.status, 0, reused.stdout + reused.stderr);
  assert.match(reused.stdout, /Retired reused-single/);
  const hosted = end("host/renamed", primary);
  assert.equal(hosted.status, 0, hosted.stdout + hosted.stderr);
  assert.match(hosted.stdout, /Retired host\/renamed/);
  const missing = end("host/missing", primary);
  assert.equal(missing.status, 1, missing.stdout + missing.stderr);
  assert.match(missing.stdout, /Worktree not found/);
  assert.equal(git(unrelated, "symbolic-ref", "HEAD").trim(), "refs/heads/main");
  const aliasOutside = end("retired", primary);
  assert.equal(aliasOutside.status, 1, aliasOutside.stdout + aliasOutside.stderr);
  assert.match(aliasOutside.stdout, /Worktree not found/);
  assert.equal(readFileSync(join(externalMain, "target/record"), "utf8"), "ignored local work");
  const dirtyOutside = end("external-dirty", primary);
  assert.equal(dirtyOutside.status, 1, dirtyOutside.stdout + dirtyOutside.stderr);
  assert.match(dirtyOutside.stderr, /Preserving external-dirty because it has uncommitted changes/);
  const result = end("--merged", paths.merged);
  assert.equal(result.status, 2, result.stdout + result.stderr);
  for (const name of ["merged", "also-merged", "reused-single", "reused-bulk", "host/renamed", "external", "nested"]) {
    assert.equal(existsSync(paths[name]), false, name);
    assert.equal(git(primary, "branch", "--list", name), "");
  }
  for (const name of ["stale", "dirty", "private", "locked", "paused", "racing-data", "external-dirty", "parent", "child"]) assert.ok(existsSync(paths[name]), name);
  assert.ok(existsSync(primary));
  assert.ok(existsSync(detached));
  assert.ok(existsSync(duplicate));
  assert.match(result.stderr, /Preserving locked because its branch is checked out in another worktree/);
  assert.ok(existsSync(join(managed, "alias")));
  assert.ok(existsSync(join(managed, "unregistered")));
  assert.match(result.stderr, /Preserving private because \.local exists/);
  assert.match(result.stderr, /Preserving paused because a Git operation is in progress/);
  assert.match(result.stderr, /Preserving parent because it contains a registered worktree/);
  assert.match(result.stderr, /Preserving late-bulk because it contains a nested checkout/);
  for (const name of ["late-single", "late-bulk"]) {
    const child = join(paths[name], "target", "child");
    assert.equal(readFileSync(join(child, ".local/record"), "utf8"), "late child data");
    assert.equal(git(child, "rev-parse", "--abbrev-ref", "HEAD").trim(), `${name}-child`);
  }
  assert.equal(readFileSync(join(paths.child, ".local/record"), "utf8"), "nested private data");
  assert.equal(git(paths.child, "rev-parse", "--abbrev-ref", "HEAD").trim(), "child");
  assert.equal(readFileSync(join(paths.private, ".local/private"), "utf8"), "invented private data");
  assert.equal(readFileSync(join(paths["racing-data"], ".local/record"), "utf8"), "late local data");
  assert.equal(git(paths.paused, "rev-parse", "MERGE_HEAD").trim(), advanced);
  assert.equal(git(primary, "rev-parse", "refs/heads/advanced").trim(), advanced);
  assert.equal(git(paths.advanced, "rev-parse", "HEAD").trim(), advanced);
  assert.equal(git(primary, "rev-parse", "refs/heads/failed-removal").trim(), merged);
  assert.match(result.stderr, /Preserving files for failed-removal/);
  assert.deepEqual(readFileSync(join(root, "branch-attempts"), "utf8").trim().split("\n"), ["reused-single", "reused-bulk"]);
  for (const name of ["reused-single", "reused-bulk"]) assert.equal(existsSync(join(managed, `second-${name}`)), false);
});

test("each failed local check stops before push or PR changes", posix, (t) => {
  const run = fixture(t);
  const result = run({ FAIL_CHECK: "check" });
  assert.notEqual(result.status, 0, result.stdout + result.stderr);
  assert.doesNotMatch(result.calls, /git push|gh pr (create|edit|ready|merge)/);
  assert.equal(run({}, ["--skip", "mac"]).status, 2);
});

test("a checked head skips the local gate and still needs independent review", posix, (t) => {
  const run = fixture(t);
  const system = execFileSync("uname", ["-s"], { encoding: "utf8" }).trim();
  const options = { CHECKED_GATE: `${sha} ${baseSha} ${system}\n`, CHANGED_PATHS: "scripts/land.sh" };
  const pending = run(options);
  assert.equal(pending.status, 1, pending.stdout + pending.stderr);
  assert.match(pending.stdout, /Guarded paths changed/);
  assert.doesNotMatch(pending.calls, /^check |gh pr merge/m);
  const reviewed = run({ ...options, REVIEW_COMMENT: `Independent review: no P1 or P2 at ${sha}` });
  assert.equal(reviewed.status, 0, reviewed.stdout + reviewed.stderr);
  assert.doesNotMatch(reviewed.calls, /^check /m);
  assert.match(reviewed.calls, /--match-head-commit/);
  assert.match(run({ ...options, CHECKED_GATE: `${"b".repeat(40)} ${baseSha} ${system}\n` }).calls, /^check /m);
  assert.match(run({ ...options, BASE_SHA: "e".repeat(40) }).calls, /^check /m);
  assert.doesNotMatch(run({ ...options, DIRTY: "1" }).calls, /git push|gh pr merge/);
});

test("only guarded paths require review of the published head", posix, (t) => {
  const run = fixture(t);
  const marker = "Independent review: no P1 or P2 at ";
  for (const CHANGED_PATHS of [
    ".github/workflows/ci.yml",
    "scripts/ci-checked-head.sh",
    "scripts/update-feed.mjs",
    "scripts/publication-guard.mjs",
    "scripts/native-macos.sh",
    "scripts/test-msix.ps1",
    "scripts/capture-picker.sh",
    "scripts/capture-picker.ps1",
    "scripts/check-offline.py",
    "scripts/check-offline.ps1",
    "scripts/check-offline.tests.ps1",
    "scripts/smoke-native.py",
    "scripts/hands-on-macos.sh",
    "scripts/windows-journey.ps1",
    "scripts/macos-journey.swift",
    "scripts/install-and-start.sh",
    "scripts/stays-up.py",
    "scripts/update-e2e.py",
    "scripts/picker-budget.mjs",
    "scripts/csl-suite.mjs",
    "scripts/native-parity.mjs",
    "scripts/a-future-gate.mjs",
    "scripts/native-macos-contrast.swift",
    "scripts/native-macos-dmg/generate.py",
    "scripts/update-picture-baselines.sh",
    "scripts/cloud-setup.sh",
    "scripts/gen.test.mjs",
    "version.txt",
    ".github/actionlint.yaml",
    "apps/desktop/src-tauri/Info.plist",
    "native/macos/Package.swift",
    "native/macos/Sources/IbisNative/App/NightlyUpdater.swift",
    "native/macos/NightlyUpdate.plist",
    "native/macos/Sources/IbisNative/App/AppUpdates.swift",
    "native/macos/Sources/IbisNative/App/OpeningToggle.swift",
    "native/macos/Sources/IbisNative/App/UpdateRelaunch.swift",
    "native/macos/Sources/IbisNative/Picker/AccessibilityWindow.swift",
    "native/macos/Sources/IbisNative/Setup/PermissionHelper.swift",
    "native/macos/Sources/IbisNative/Settings/SettingsWindow.swift",
    "native/macos/Sources/IbisNative/Picker/PickerStore.swift",
    "native/macos/Sources/IbisNative/Picker/PickerPanel.swift",
    "native/macos/Info.plist",
    "native/macos/Sources/IbisNative/App/IbisApplication.swift",
    "native/windows/package/package.py",
    "native/linux/deb/build.sh",
    "native/linux/src/main.rs",
    "native/windows/IbisPicker/PickerWindow.xaml.cs",
    "crates/ibis-cli/src/daemon/unix.rs",
    "crates/ibis-cli/src/daemon/windows.rs",
    "crates/ibis-core/src/destination/mod.rs",
    "crates/ibis-core/src/destination/table.rs",
    "crates/ibis-core/src/contract/picker.rs",
    "crates/ibis-engine/src/delivered.rs",
    "crates/ibis-engine/src/delivered/tests.rs",
    "crates/ibis-engine/src/grants/tests.rs",
    "crates/ibis-native/src/paste/delivery.rs",
    "apps/desktop/src-tauri/src/delivery.rs",
    "apps/desktop/src-tauri/src/destination.rs",
    "apps/desktop/src-tauri/src/notice.rs",
    "apps/desktop/src-tauri/src/login_item/linux.rs",
    "apps/desktop/src-tauri/src/placement/macos.rs",
    "apps/desktop/src/features/picker/session.ts",
    "apps/desktop/src-tauri/capabilities/default.json",
    "apps/desktop/src-tauri/src/updater/offer.rs",
    ".github/pull_request_template.md",
    ".cargo/config.toml",
    "deny.toml",
    "nix/package.nix",
    "Cargo.lock",
    "apps/desktop/pnpm-lock.yaml",
    "apps/desktop/src-tauri/icons/source/com.ibiscite.ibis.desktop",
  ]) {
    const refused = run({ CHANGED_PATHS, REVIEW_COMMENT: marker + "b".repeat(40) });
    assert.equal(refused.status, 1, CHANGED_PATHS);
    assert.ok(refused.stdout.includes(marker + sha), refused.stdout);
    assert.doesNotMatch(refused.calls, /gh pr merge/);
  }
  for (const CHANGED_PATHS of [
    "native/macos/Sources/IbisNative/App/ReviewState.swift",
    "native/macos/Sources/IbisNative/Picker/PickerView.swift",
    "native/macos/Sources/IbisNative/Picker/PickerPasteFeedback.swift",
    "native/macos/Sources/IbisNative/Picker/Placement.swift",
    "native/macos/Sources/IbisNative/Setup/PermissionCard.swift",
    "native/macos/Sources/IbisNative/PickerWords.swift",
    "native/linux/src/settings.rs",
    "native/windows/IbisPicker/PickerWindow.xaml",
    "locales/en-US.ftl",
    "docs/design/macos.md",
    "apps/desktop/gallery/canvas.mjs",
    "scripts/gen.mjs",
    "scripts/gen-settings.mjs",
    "scripts/gen-swift.mjs",
    "native/linux/deb/README.md",
    "native/windows/package/README.md",
  ]) {
    const result = run({ CHANGED_PATHS });
    assert.equal(result.status, 0, CHANGED_PATHS);
    assert.doesNotMatch(result.calls, /--json comments/);
    assert.match(result.calls, /gh pr merge/);
  }
});

test("landing a Tauri feature is refused before checks or push", posix, (t) => {
  const result = fixture(t)({ PR_TITLE: "feat(picker): add a shelf", CHANGED_PATHS: "apps/desktop/src/Picker.tsx" });
  assert.equal(result.status, 1);
  assert.match(result.stdout, /Tauri is on life support/);
  assert.doesNotMatch(result.calls, /^check |git push|gh pr merge/m);
});

test("existing PR text survives caller overrides; drafts become ready for auto-merge", posix, (t) => {
  const run = fixture(t);
  for (const author of ["diyanko", "ibis-release[bot]"]) {
    const result = run({ AUTHOR: author, DRAFT: "true" }, ["--title", "ci: caller title", "--body-file", "supplied-body"]);
    assert.equal(result.status, 0, result.stdout + result.stderr);
    assert.match(result.mergeBody, /^Reviewed body\.\n\n## Handoff\nExisting instructions\./);
    assert.match(result.mergeBody, /Signed-off-by: Synthetic <synthetic@example.org>\nAssisted-by: Codex/);
    assert.match(result.calls, /gh pr ready 42/);
    assert.match(result.calls, /pr-lint.mjs --title fix: preserve the reviewed title/);
    assert.doesNotMatch(result.calls, /gh pr (create|edit)/);
    assert.doesNotMatch(result.mergeBody, /Caller supplied body/);
  }
  const created = run({ HAS_PR: "0" }, ["--title", "ci: caller title", "--body-file", "supplied-body"]);
  assert.equal(created.status, 0, created.stdout + created.stderr);
  assert.match(created.body, /^Caller supplied body\./);
  assert.match(created.calls, /pr create .*--title ci: caller title/);
});

test("dirty files, moving heads, wrong owners and failed push refuse auto-merge", posix, (t) => {
  const run = fixture(t);
  for (const env of [{ BRANCH: "main" }, { BRANCH: "HEAD" }, { DIRTY: "1" }, { STATUS_ERROR: "74" }, { MOVE_HEAD: "1" }, { PUSH_STATUS: "73" }, { GH_ACTOR: "someone" }, { AUTHOR: "someone" }, { FORK: "true" }, { PR_SHA: "b".repeat(40) }]) {
    const result = run(env);
    assert.notEqual(result.status, 0, JSON.stringify(env) + result.stdout + result.stderr);
    assert.doesNotMatch(result.calls, /gh pr merge/);
  }
  assert.doesNotMatch(run({ DRAFT: "true", READY_STATUS: "74" }).calls, /gh pr merge/);
  assert.equal(run({ MERGE_STATUS: "74" }).status, 74);
});

test("a stale pull request head retries while the checked commit is published", posix, (t) => {
  const run = fixture(t);
  const old = "b".repeat(40), moved = "c".repeat(40);
  const reads = (result) => [...result.calls.matchAll(/^gh pr view .*--json headRefOid /gm)].length;
  const sleeps = (result) => [...result.calls.matchAll(/^sleep 1$/gm)].length;
  const recovered = run({ STALE_PR_SHA: old, DRAFT: "true" });
  assert.equal(recovered.status, 0, recovered.stdout + recovered.stderr);
  assert.equal(reads(recovered), 2);
  assert.equal(sleeps(recovered), 1);
  assert.match(recovered.calls, /^git ls-remote --exit-code origin refs\/heads\/ci\/synthetic$/m);
  assert.match(recovered.calls, new RegExp("gh pr merge .*--match-head-commit " + sha));

  const different = run({ PR_SHA: old, PUBLISHED_SHA: moved, DRAFT: "true" });
  assert.equal(different.status, 1);
  assert.equal(reads(different), 1);
  assert.equal(sleeps(different), 0);
  assert.match(different.stdout, /PR head moved/);
  assert.doesNotMatch(different.calls, /gh pr (ready|merge)/);

  const missing = run({ PR_SHA: old, PUBLISHED_SHA: "", DRAFT: "true" });
  assert.equal(missing.status, 1);
  assert.equal(reads(missing), 1);
  assert.equal(sleeps(missing), 0);
  assert.doesNotMatch(missing.calls, /gh pr (ready|merge)/);

  const stuck = run({ PR_SHA: old, DRAFT: "true" });
  assert.equal(stuck.status, 1);
  assert.equal(reads(stuck), 6);
  assert.equal(sleeps(stuck), 5);
  assert.doesNotMatch(stuck.calls, /gh pr (ready|merge)/);
});

test("a red main lands only fixes and reverts; an unknown state does not block", posix, (t) => {
  const run = fixture(t);
  for (const PR_TITLE of ["fix: preserve the reviewed title", "fix(ci)!: restore main", "revert: undo the shelf"]) {
    const result = run({ MAIN_CI: "failure", PR_TITLE });
    assert.equal(result.status, 0, PR_TITLE + result.stdout + result.stderr);
  }
  const refused = run({ MAIN_CI: "failure", PR_TITLE: "feat: add a shelf" });
  assert.equal(refused.status, 1);
  assert.match(refused.stdout, /Main is red \(https:\/\/example\.invalid\/actions\/runs\/9\)/);
  assert.doesNotMatch(refused.calls, /cargo |git push|gh pr (create|ready|merge)/);
  for (const MAIN_CI of ["success", "error"]) assert.equal(run({ MAIN_CI, PR_TITLE: "feat: add a shelf" }).status, 0, MAIN_CI);
});
