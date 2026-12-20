#!/usr/bin/env python3
"""Run the checks that cover what changed, and say what still needs a device.

    scripts/dev.sh verify [BASE] [--dry-run]

BASE defaults to origin/main. Uncommitted changes count. Each changed area maps
to its narrowest real check; a change to a lower crate also tests the crates
that use it. What this machine cannot check (another system's app, real Word)
is listed at the end, so "done" means proven or named as still open.
"""

import json
import os
import platform
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def changed(base):
    """Paths changed since BASE, committed or not."""
    def git(*args):
        return os.fsdecode(subprocess.run(
            ["git", *args], cwd=ROOT, capture_output=True, check=True
        ).stdout)

    merge = git("merge-base", "--", base, "HEAD").strip()
    os.environ["IBIS_DESIGN_BASE"] = merge
    paths = set(git("diff", "--name-only", "--no-renames", "-z", merge, "--").split("\0"))
    paths.update(git("diff", "--name-only", "--no-renames", "-z", "--cached", "--").split("\0"))
    paths.update(git("ls-files", "-z", "--others", "--exclude-standard").split("\0"))
    paths.discard("")
    return sorted(paths)


def crates():
    """Each workspace crate's folder, package name and the workspace crates it uses."""
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"],
        cwd=ROOT, capture_output=True, text=True, check=True).stdout)
    found = {}
    for package in meta["packages"]:
        folder = Path(package["manifest_path"]).parent.relative_to(ROOT).as_posix()
        uses = {dep["name"] for dep in package["dependencies"] if dep.get("path")}
        found[package["name"]] = (folder, uses)
    return found


def affected(paths, workspace):
    """Changed crates and every workspace crate that uses one of them."""
    hit = {name for name, (folder, _) in workspace.items() if any(p.startswith(folder + "/") for p in paths)}
    if any(p in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml") for p in paths):
        hit = set(workspace)
    grew = True
    while grew:
        grew = False
        for name, (_, uses) in workspace.items():
            if name not in hit and uses & hit:
                hit.add(name)
                grew = True
    return sorted(hit)


def plan(paths, system):
    steps, devices = [], []
    under = lambda *prefixes: [p for p in paths if p.startswith(prefixes)]
    workspace = crates()
    rust = [name for name in affected(paths, workspace) if workspace[name][0].startswith("crates/")]
    if rust:
        packages = [arg for name in rust for arg in ("-p", name)]
        files = [p for p in under("crates/") if p.endswith(".rs") and (ROOT / p).exists()]
        if files:
            steps.append(("format", ["rustfmt", "--edition", "2024", "--check", *files]))
        steps.append(("lint", ["cargo", "clippy", "--locked", "--all-targets", *packages, "--", "-D", "warnings"]))
        steps.append(("Rust tests", ["bash", "scripts/dev.sh", "check", "tests", *packages]))
    if "ibis-engine" not in rust and under("native/", "plugins/", "brand/", "docs/patterns.md", "crates/", "scripts/gen"):
        steps.append(("design boundaries", ["cargo", "test", "--locked", "-p", "ibis-engine", "--test", "engine", "design_scale"]))
    plugins = [name for name in ("word", "obsidian", "libreoffice") if under(f"plugins/{name}/")]
    google_docs = under(
        "plugins/google-docs/", "plugins/word/client.mjs", "plugins/word/session.mjs",
        "plugins/word/deadlines.generated.mjs", "plugins/word/picker-inputs.generated.mjs",
        "crates/ibis-cli/src/word/gdocs.rs", "crates/ibis-cli/src/word/picker.rs",
        "crates/ibis-engine/src/google_docs.rs",
    )
    if google_docs:
        plugins.append("google_docs")
    if plugins and "ibis" not in rust:
        filters = [f"plugins::{name}" for name in plugins]
        steps.append(("plugin tests", ["cargo", "test", "--locked", "-p", "ibis", "--test", "all", "--", "--exact", *filters]))
    generator_inputs = ("crates/ibis-engine/src/method.rs", "crates/ibis-engine/src/picker/layout.rs")
    if under("scripts/"):
        steps.append(("script checks", ["bash", "scripts/dev.sh", "check", "scripts"]))
    elif any(path in paths for path in generator_inputs) or under(
        "locales/", "crates/ibis-core/", "crates/ibis-engine/src/settings/"
    ):
        steps.append(("generated files", ["node", "scripts/gen.mjs", "--check"]))
    if under("plugins/word/"):
        devices.append("Word pane: open it in real Word on Windows and Mac (docs/release-test.md section 3)")
    if google_docs:
        devices.append("Google Docs: use a throwaway account in Chrome on Mac, Windows and Ubuntu "
                       "for the connection, citation, Undo and copy checks (plugins/google-docs/README.md)")
    if under("website/"):
        steps.append(("website", ["node", "website/build.mjs"]))
    apps = {"macos": "native/macos/", "windows": "native/windows/", "linux": "native/linux/"}
    touched_engine = bool(rust)
    touched_dev = "scripts/dev.sh" in paths
    for app, folder in apps.items():
        if app == system and (under(folder) or touched_engine or touched_dev):
            steps.append((f"{app} app", ["bash", "scripts/dev.sh", "smoke"]))
        elif touched_dev:
            devices.append(f"{app} app: run scripts/dev.sh smoke with the default and shared Cargo targets")
        elif under(folder):
            devices.append(f"{app} app: CI builds it; check the changed screens on a real {app} machine")
    if touched_engine:
        devices.append("Engine change: open the picker, search and cite on the other systems (docs/release-test.md section 2)")
    return steps, devices


def main(argv):
    dry = "--dry-run" in argv
    args = [a for a in argv if a != "--dry-run"]
    base = args[0] if args else "origin/main"
    system = {"Darwin": "macos", "Windows": "windows"}.get(platform.system(), "linux")
    if os.environ.get("MSYSTEM"):
        system = "windows"
    try:
        paths = changed(base)
    except subprocess.CalledProcessError as error:
        detail = os.fsdecode(error.stderr).strip() or f"exit status {error.returncode}"
        print(f"Cannot detect changes since {base!r}: {shlex.join(error.cmd)} failed: {detail}", file=sys.stderr)
        return 1
    except OSError as error:
        print(f"Cannot detect changes since {base!r}: {error}", file=sys.stderr)
        return 1
    if not paths:
        print("Nothing changed since", base)
        return 0
    steps, devices = plan(paths, system)
    failed = []
    for name, command in steps:
        print(f"==> {name}: {shlex.join(command)}", flush=True)
        if dry:
            continue
        # On Windows, CreateProcess searches System32 for bash.exe before PATH.
        # Use the Bash on PATH so Git Bash checks keep running under Git Bash.
        if command[0] == "bash":
            command = [shutil.which("bash") or "bash", *command[1:]]
        if subprocess.run(command, cwd=ROOT).returncode != 0:
            failed.append(name)
    print()
    if not steps:
        print("No machine check covers these changes (docs or text only).")
    for line in devices:
        print("Still needs a device:", line)
    if failed:
        print("Failed:", ", ".join(dict.fromkeys(failed)))
        return 1
    if steps and not dry:
        print("Every check that covers the change passed.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
