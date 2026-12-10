// Run the sweep on a throwaway repository with a stand-in for gh.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const script = new URL("./sweep.sh", import.meta.url).pathname;
const skip = process.platform === "win32";

function repository(t) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "ibis-sweep-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (cwd, ...args) => execFileSync("git", args, { cwd, encoding: "utf8", stdio: "pipe" });
  const main = join(root, "main");
  git(root, "init", "-q", "--bare", "-b", "main", "origin.git");
  git(root, "clone", "-q", "origin.git", "main");
  git(main, "config", "user.email", "sweep@example.org");
  git(main, "config", "user.name", "Sweep");
  mkdirSync(join(main, "scripts"));
  writeFileSync(join(main, ".gitignore"), "/target/\n/.local/\n");
  writeFileSync(join(main, "README.md"), "Invented\n");
  git(main, "add", ".");
  git(main, "commit", "-q", "-m", "start");
  git(main, "push", "-q", "origin", "main");
  // The stand-in answers each branch's pull request state from its name.
  const gh = join(root, "gh");
  writeFileSync(gh, `#!/bin/sh
case "$4" in
  reused-*) echo "MERGED 0000000" ;;
  merged-*) echo "MERGED $(git rev-parse "$4")" ;;
  closed-*) echo "CLOSED $(git rev-parse "$4")" ;;
  open-*) echo OPEN ;;
esac
`);
  chmodSync(gh, 0o755);
  const stamp = (hours) => {
    const d = new Date(Date.now() - hours * 3_600_000), two = (n) => String(n).padStart(2, "0");
    return `${d.getFullYear()}${two(d.getMonth() + 1)}${two(d.getDate())}${two(d.getHours())}${two(d.getMinutes())}`;
  };
  const tree = (branch, { hours = 48, ...files } = {}) => {
    const path = join(root, "trees", branch);
    git(main, "worktree", "add", "-q", "-b", branch, path, "origin/main");
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(join(path, name, ".."), { recursive: true });
      writeFileSync(join(path, name), text);
    }
    if (hours) execFileSync("find", [path, "-exec", "touch", "-t", stamp(hours), "{}", "+"]);
    return path;
  };
  const scratch = join(root, "tmp");
  mkdirSync(scratch);
  const sweep = (...args) => spawnSync("bash", [join(main, "scripts", "sweep.sh"), ...args], {
    encoding: "utf8", timeout: 30_000,
    env: { ...process.env, CI: "", IBIS_SWEEP_GH: gh, IBIS_SWEEP_IDLE_MINUTES: "60",
      IBIS_SWEEP_TARGET_MB: "1", TMPDIR: scratch, HOME: root },
  });
  execFileSync("cp", [script, join(main, "scripts", "sweep.sh")]);
  return { main, git, tree, sweep, stamp, scratch };
}

test("the sweep removes finished idle trees and keeps every other one", { skip }, (t) => {
  const { main, git, tree, sweep, stamp } = repository(t);
  const merged = tree("merged-idle", { "target/debug/ibis": "build" });
  const landed = tree("landed-old");
  const reused = tree("reused-branch", { hours: 3, "work.txt": "after the merge" });
  git(reused, "add", "work.txt");
  git(reused, "commit", "-q", "-m", "more");
  execFileSync("find", [reused, "-exec", "touch", "-t", stamp(3), "{}", "+"]);
  const closed = tree("closed-recent", { hours: 3 });
  const onMain = tree("landed-recent", { hours: 2 });
  const open = tree("open-work", { "target/debug/ibis": "build" });
  const fresh = tree("merged-fresh", { hours: 0 });
  const dirty = tree("merged-dirty", { "notes.txt": "uncommitted" });
  const notes = tree("merged-notes", { "target/debug/ibis": "build", ".local/plan.md": "mine" });
  const deadLock = tree("merged-dead-lock");
  git(main, "worktree", "lock", "--reason", "claude agent x (pid 999999 start now)", deadLock);
  const detached = join(main, "..", "trees", "review");
  git(main, "worktree", "add", "-q", "--detach", detached, "origin/main");
  execFileSync("find", [detached, "-exec", "touch", "-t", stamp(48), "{}", "+"]);
  const liveLock = tree("merged-live-lock");
  git(main, "worktree", "lock", "--reason", `claude agent y (pid ${process.pid} start now)`, liveLock);

  const preview = sweep("--dry-run");
  assert.equal(preview.status, 0, preview.stderr);
  assert.match(preview.stdout, /remove .*merged-idle \(pull request merged\)/);
  assert.ok(existsSync(merged), "a dry run changes nothing");

  const result = sweep();
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!existsSync(merged), "a merged, clean, idle tree goes");
  assert.ok(!existsSync(deadLock), "a lock whose process ended does not hold a tree");
  assert.ok(!existsSync(landed), "a tree already on main goes after a day");
  assert.ok(!existsSync(detached), "so does a detached review tree");
  assert.ok(existsSync(onMain), "a tree with no pull request waits a day");
  assert.ok(existsSync(reused), "a branch reused after its merge waits a day");
  assert.ok(existsSync(closed), "a closed pull request waits a day");
  assert.ok(existsSync(join(open, "target")), "an open pull request keeps its build");
  assert.ok(existsSync(fresh), "recent changes keep a tree");
  assert.ok(existsSync(join(dirty, "notes.txt")), "uncommitted work keeps a tree");
  assert.ok(existsSync(liveLock), "a live lock keeps a tree");
  assert.ok(existsSync(join(notes, ".local/plan.md")), "ignored notes stay");
  assert.ok(!existsSync(join(notes, "target")), "but their tree's build output goes");
  assert.match(git(main, "branch", "--list", "merged-idle"), /merged-idle/, "branches stay");
  assert.ok(existsSync(main));
});

test("the sweep caps build output and clears old scratch", { skip }, (t) => {
  const { main, tree, sweep, stamp, scratch } = repository(t);
  const age = (path, hours) => execFileSync("find", [path, "-exec", "touch", "-t", stamp(hours), "{}", "+"]);
  // The main checkout is in use: over the cap, only incremental data goes.
  mkdirSync(join(main, "target/debug/incremental"), { recursive: true });
  writeFileSync(join(main, "target/debug/incremental/state"), Buffer.alloc(2 << 20));
  writeFileSync(join(main, "target/debug/ibis"), "build");
  writeFileSync(join(main, "work.txt"), "today");
  age(join(main, "target"), 2);
  // An open pull request idle for a week loses its build, never its work.
  const idle = tree("open-idle", { hours: 24 * 7, "target/debug/ibis": "build", "native/linux/target/x": "gtk" });
  const building = tree("open-building", { hours: 0, "target/debug/incremental/x": "now" });
  const old = join(scratch, "ibis-journey-old"), fresh = join(scratch, "ibis-journey-new");
  mkdirSync(old); mkdirSync(fresh);
  writeFileSync(join(old, "shot.png"), "old");
  age(old, 30);

  mkdirSync(join(main, ".local/website-review/live"), { recursive: true });
  writeFileSync(join(main, ".local/website-review/live/home.png"), "old shot");
  writeFileSync(join(main, ".local/handoff.md"), "old note");
  writeFileSync(join(main, ".local/today.png"), "new shot");
  age(join(main, ".local/website-review"), 24 * 4);
  age(join(main, ".local/handoff.md"), 24 * 4);

  const result = sweep();
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!existsSync(join(main, ".local/website-review")), "old captures in notes go");
  assert.ok(existsSync(join(main, ".local/handoff.md")), "old notes stay");
  assert.ok(existsSync(join(main, ".local/today.png")), "new captures stay");
  assert.ok(!existsSync(join(main, "target/debug/incremental")), "incremental data goes past the cap");
  assert.ok(existsSync(join(main, "target/debug/ibis")), "the rest of an active build stays under the cap");
  assert.ok(!existsSync(join(idle, "target")) && !existsSync(join(idle, "native/linux/target")), "an idle checkout loses its builds");
  assert.ok(existsSync(idle), "but keeps its files");
  assert.ok(existsSync(join(building, "target")), "a build written in the last half hour stays");
  assert.ok(!existsSync(old), "day-old scratch goes");
  assert.ok(existsSync(fresh), "new scratch stays");
});

test("the sweep does nothing in CI", { skip }, (t) => {
  const { tree, sweep } = repository(t);
  const merged = tree("merged-idle");
  const result = spawnSync("bash", [script], { encoding: "utf8", env: { ...process.env, CI: "true" } });
  assert.equal(result.status, 0);
  assert.ok(existsSync(merged));
  assert.equal(sweep("--bogus").status, 2);
});
