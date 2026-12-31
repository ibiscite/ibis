#!/usr/bin/env python3
"""Check only what a change touches, and say only what went wrong.

    scripts/dev.sh verify [BASE] [--quick] [--dry-run]
    scripts/verify.py BASE --needs-macos      whether GitHub should ask for a Mac
    scripts/verify.py BASE --needs-swift      whether it must not merge without one
    scripts/verify.py BASE --needs-tests      whether it holds more than pages nothing reads

BASE defaults to origin/main. Uncommitted changes count. Formatting and
generated files are put right rather than reported. Each check prints one line,
or the start of its failure and where the rest is. A tree that already passed
is not checked again. GitHub runs every test, so the slow ones run here only
when the change is in their area.

--quick leaves out the apps, and runs only the tests nearest the change and
those that compare the whole repository with a list. A push runs --push: only
what takes seconds, formatting and lock files. GitHub checks the rest before a
merge, and attaches the generated files when they are stale.
"""

import json
import os
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
from contextlib import suppress
from pathlib import Path
from time import monotonic

import build_turn

ROOT = Path(__file__).resolve().parent.parent
LOGS = ROOT / ".local/verify"
LIMIT = 30 * 60  # No check takes this long, so one that does hangs and nobody may be watching.

# Tests that compare the whole repository with a list. Any app, plugin or word
# can break them.
LISTS = ("(package(=ibis-engine) & test(/^(design_scale|parity|catalogue)::|declared_actions$/)) | "
         "(package(=ibis) & test(/^commands::windows::/))")

# Slow tests, and the only places a change can break them. Everything else in a
# changed crate always runs.
# Word, Writer and Google Docs all load this client and its two imports.
WORD_CLIENT = ("plugins/word/client.mjs", "plugins/word/action-errors.generated.mjs", "plugins/word/deadlines.generated.mjs")
PROFILE = "plugins/test-profile.mjs"
DOCUMENTS = "crates/ibis-engine/src/service/document/"
LIBREOFFICE = ("plugins/libreoffice/", "crates/ibis-cli/tests/writer.rs", "crates/ibis-cli/tests/node_tests/", "crates/ibis-cli/src/libreoffice.rs",
               "crates/ibis-engine/src/libreoffice.rs", DOCUMENTS)
DAEMON = ("crates/ibis-link/", "crates/ibis-cli/src/daemon", "crates/ibis-cli/src/rpc.rs", "crates/ibis-cli/src/server.rs")
AREAS = {
    "plugins::word": ("(test(=plugins::word) + test(=plugins::word_revisions))", (
        PROFILE, "plugins/word/", "crates/ibis-cli/src/word", DOCUMENTS)),
    "Word through the daemon": ("(binary_id(=ibis::daemon) & test(/word/))", (
        *DAEMON, "crates/ibis-cli/src/word", "crates/ibis-cli/tests/daemon.rs", "crates/ibis-engine/src/picker/",
        "crates/ibis-engine/src/grants", DOCUMENTS)),
    "plugins::libreoffice": ("test(/^plugins::libreoffice/)", (*LIBREOFFICE, *WORD_CLIENT, PROFILE)),
    # Both groups install the add-on and run `libreoffice edit`, which shares Word's document edits.
    "live Writer": ("test(/^plugins::writer_leaves_what_a_person_wrote_alone/)", (
        *LIBREOFFICE, PROFILE, "crates/ibis-engine/src/test_support.rs",
        "crates/ibis-cli/src/lib.rs", "crates/ibis-cli/src/main.rs", "crates/ibis-cli/src/word.rs",
        "crates/ibis-engine/src/word/", "crates/ibis-engine/src/service/document.rs",
        "crates/ibis-engine/src/integrations/destinations/libreoffice.rs", "crates/ibis-engine/src/protocol.rs",
        # Document edits share citation fields, identifiers and file handling across these crates.
        "crates/ibis-core/", "crates/ibis-os/", "crates/ibis-cli/Cargo.toml", "crates/ibis-engine/Cargo.toml",
        "crates/ibis-engine/src/picker/correction.rs",
        "crates/ibis-engine/src/library/identity.rs", "crates/ibis-engine/src/settings/custom_styles.rs",
        "crates/ibis-csl/", "crates/ibis-engine/src/format", "crates/ibis-engine/src/service/formatting.rs",
        "crates/ibis-engine/src/outputs.rs", "crates/ibis-engine/src/catalogue.rs", "locales/")),
    "plugins::google_docs": ("test(=plugins::google_docs)", (
        "plugins/google-docs/", *WORD_CLIENT, "plugins/word/served.mjs", "plugins/word/session.mjs",
        "plugins/word/scene.mjs", "crates/ibis-cli/src/word/gdocs/",
        "crates/ibis-cli/src/word/gdocs.rs", "crates/ibis-engine/src/word/", "crates/ibis-cli/src/word/picker.rs", "crates/ibis-engine/src/google_docs.rs")),
    "plugins::obsidian": ("test(=plugins::obsidian)", (
        PROFILE, "plugins/obsidian/", "crates/ibis-cli/src/obsidian.rs", "crates/ibis-engine/src/obsidian.rs")),
    "large office files": ("(package(=ibis-sources) & test(/^document::office::/))", (
        "crates/ibis-sources/src/document", "crates/ibis-sources/src/child")),
    "every output": ("test(/^cite_options::per_key/) + test(/^all_styles_match_node/)", (
        "crates/ibis-csl/", "crates/ibis-core/src/", "crates/ibis-engine/src/format", "crates/ibis-engine/src/outputs.rs",
        "crates/ibis-cli/src/commands/")),
    "settings that will not save": ("test(/^settings::owner::/)", ("crates/ibis-engine/src/settings",)),
    "daemon deadlines": ("test(/^a_listening_daemon_in_transition|_dripping_ack_|^the_daemon_recovers_after/)", (
        *DAEMON, "crates/ibis-cli/tests/daemon.rs")),
    "saves stopped at every step": ("(binary_id(=ibis::daemon) & test(/^stopped::/))", (
        "crates/ibis-os/src/", "crates/ibis-engine/src/write/", "crates/ibis-engine/src/library/",
        "crates/ibis-engine/src/home/library", "crates/ibis-engine/src/settings", "crates/ibis-cli/src/settings_backup.rs",
        "crates/ibis-cli/src/headless.rs", "crates/ibis-cli/tests/stopped/")),
    "library size limits": ("test(/^file_sources::record_caps/)", ("crates/ibis-sources/src/", "crates/ibis-sources/tests/")),
}
DEPENDENCIES = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/")
NEXTEST = ["cargo", "nextest", "run", "--cargo-quiet", "--locked", "--workspace"]
GENERATE = ["node", "scripts/gen.mjs"]
GENERATE_NATIVE = [*GENERATE, "--native"]
GENERATOR_INPUTS = ("scripts/gen", "locales/", "crates/ibis-core/", "crates/ibis-engine/src/", "crates/ibis-cli/src/",
                    "docs/cli.md", "plugins/obsidian/main.js", "native/", "fixtures/engine-contract", "fixtures/cli-", "fixtures/mcp-")


def git(*args, **env):
    return os.fsdecode(subprocess.run(["git", *args], cwd=ROOT, capture_output=True, check=True,
                                      env={**os.environ, **env}).stdout)


def tree():
    """What the checkout holds now, committed or not, as one Git tree."""
    with tempfile.TemporaryDirectory() as folder:
        index = Path(folder) / "index"
        shutil.copyfile(ROOT / git("rev-parse", "--git-path", "index").strip(), index)
        git("add", "--all", GIT_INDEX_FILE=str(index))
        return git("write-tree", GIT_INDEX_FILE=str(index)).strip()


def between(old, new):
    return [path for path in git("diff", "--name-only", "--no-renames", "-z", old, new).split("\0") if path]


def package(path):
    folder = path.split("/")[1]
    return "ibis" if folder == "ibis-cli" else folder


def near(path):
    """The tests beside a changed Rust file: those of its module, or of its test file."""
    if not (ROOT / path).exists():
        return None
    crate, kind, *names = path.removesuffix(".rs").split("/")[1:]
    if kind == "tests":
        if len(names) == 1 and f"\nmod {names[0]};" not in "".join(
                file.read_text(encoding="utf-8") for file in (ROOT / "crates" / crate / "tests").glob("*.rs")):
            return f"binary_id(={package(path)}::{names[0]})"
        module = names[0]
    elif kind == "src" and names[0] not in ("lib", "main", "bin"):
        module = "::".join(names[:-1] or [names[0].removesuffix("_tests")])
    else:
        return None
    return f"(package(={package(path)}) & test(/^{module}(::|_tests::)/))"


def tests(paths, quick):
    """The nextest filter for a change, or None when no test covers it."""
    rust = [path for path in paths if path.startswith("crates/")]
    everything = any(path.startswith(DEPENDENCIES) for path in paths)
    areas = {name: any(path.startswith(places) for path in paths) for name, (_, places) in AREAS.items()}
    slow = [AREAS[name][0] for name, touched in areas.items() if not touched and not everything]
    chosen = [near(path) for path in rust if path.endswith(".rs") and path.count("/") > 2]
    chosen += [AREAS[name][0] for name, touched in areas.items() if touched]
    if any(path.startswith(("crates/", "native/", "plugins/", "brand/", "locales/", "docs/cli.md", "fixtures/")) for path in paths):
        chosen.append(LISTS)
    # The CLI embeds the pane and sidebar. Its tests check the served assets
    # and catalogue labels that the JavaScript suites cannot check alone.
    if any(path.startswith("plugins/word/") for path in paths):
        chosen.append("(package(=ibis) & test(/^word::/))")
    elif any(path.startswith(("plugins/google-docs/", "crates/ibis-cli/src/word/gdocs/")) for path in paths):
        chosen.append("(package(=ibis) & test(/^word::gdocs::/))")
    if any(path.startswith("plugins/pandoc/") for path in paths):
        chosen.append("test(=fidelity::pandoc_filter_renders_what_the_bib_renders)")
    if any(path.startswith("crates/ibis-engine/src/abilities/") for path in paths):
        chosen.append("test(=proposals::commands::command_record)")
    if everything or any(path.startswith("fixtures/") for path in paths):
        chosen.append("all()" if not quick else LISTS)
    elif not quick:
        # These three libraries bundle their top-level tests into integration
        # programs that check their own membership. Helpers under tests/support
        # can be included by other crates, so keep their reverse dependencies.
        integration = {path for path in rust if re.fullmatch(r"crates/ibis-(core|engine|sources)/tests/[^/]+\.rs", path)}
        changed = {package(path) for path in rust if path not in integration
                   and (ROOT / "/".join(path.split("/")[:2]) / "Cargo.toml").exists()}
        if any(path.startswith("locales/") for path in paths):
            changed.add("ibis-engine")
        chosen += [f"(package(={name}) & kind(test))" for name in {package(path) for path in integration} - changed]
        chosen += [f"rdeps(={name})" for name in changed]
    chosen = sorted(set(filter(None, chosen)))
    if not chosen:
        return None
    if chosen == [LISTS]:
        return LISTS  # None of the slow tests are in these lists.
    return f"({' + '.join(chosen)})" + (f" - ({' + '.join(slow)})" if slow else "")


# Pages that no build, test, package or website takes in. The guide to the commands is
# generated, the website prints the page on AI apps, and the packages carry NOTICE.md.
PAGES = re.compile(r"(docs/(?!(cli|connect-assistants)\.md$)|\.agents/|(?!NOTICE\.md$)[^/]+$).*(?<=\.md)$")


def tests_needed(paths):
    """Whether GitHub tests a pull request at all. Main always tests everything."""
    return not paths or not all(map(PAGES.match, paths))


APPS = {"macos": ("native/macos/", "scripts/native-macos.sh"), "windows": ("native/windows/",), "linux": ("native/linux/",)}


def app_needs(app, paths):
    """Whether a change can break APP: its own files, or the core, which every app holds whole."""
    return any(path.startswith((*APPS[app], *DEPENDENCIES, "locales/", "scripts/dev.sh", ".github/workflows/ci.yml"))
               or path.startswith("crates/") and "/src/" in path and not re.search(r"(^|[/_])tests?(\.rs|/)", path)
               for path in paths)


# What the Swift app is written or generated from (scripts/gen.mjs). Only a Mac build
# notices Swift that no longer fits it.
SWIFT = ("native/macos/", "crates/ibis-link/", "crates/ibis-native-ffi/", "crates/ibis-gen/", "scripts/gen", "crates/ibis-core/src/contract",
         "crates/ibis-core/src/destination", *(f"crates/ibis-engine/src/{name}" for name in (
             "actions", "keys.rs", "method.rs", "picker/design.rs", "picker/layout.rs", "picker/words.rs",
             "preview/contract", "request.rs", "service/document/placement.rs", "settings")))


def swift_needs(paths, base):
    """Whether a change can stop the Mac app from compiling. English counts when a word goes,
    and so does a Rust file or manifest with code that only a Mac compiles."""
    def words(text):
        return set(re.findall(r"^([a-z][\w-]*) =", text, re.MULTILINE))
    def mac_only(path):
        file = ROOT / path
        return path.startswith("crates/") and path.endswith((".rs", ".toml")) and (
            re.search(r"/mac(os)?[/.]", path)
            or file.is_file() and re.search(r'target_(os|vendor) = "(macos|apple)"', file.read_text(encoding="utf-8")))
    english = "locales/en-US.ftl"
    return any(path.startswith(SWIFT) or mac_only(path) for path in paths) or english in paths and bool(
        words(git("show", f"{base}:{english}")) - words((ROOT / english).read_text(encoding="utf-8")))


def script_checks(paths):
    """Run the known Python consumers, or the whole suite for any other script."""
    # serial.test imports verify, which imports build_turn.
    consumers = {
        "verify.py": ("serial", "verify"),
        "build_turn.py": ("serial", "verify"),
        "serial.sh": ("serial",),
        "why.py": ("why",),
        "native_check.py": ("native_check",),
        "kept_clipboard.py": ("kept_clipboard",),
    }
    selected = set()
    for path in paths:
        name = path.removeprefix("scripts/")
        if name in consumers:
            selected.update(consumers[name])
        elif "/" not in name and name.endswith(".test.py") and (ROOT / path).is_file():
            selected.add(name.removesuffix(".test.py"))
        else:
            return [("script tests", ["bash", "scripts/dev.sh", "check", "scripts", "--no-gen"])]
    return [(f"{name} tests", [sys.executable, "-B", f"scripts/{name}.test.py"]) for name in sorted(selected)]


def native_script_or_test(path):
    """gen.mjs neither writes these files nor scans them for catalogue lookups."""
    return (path.startswith(("native/macos/Tests/", "native/windows/ContractTests/", "native/windows/qualification/"))
            or path.startswith("native/") and path.endswith((".py", ".ps1", ".sh")))


def plan(paths, system, quick=False):
    """What puts files right, what checks them, and what still needs a machine."""
    fixes, steps, devices = [], [], []
    under = lambda *prefixes: [path for path in paths if path.startswith(prefixes)]
    rust = [path for path in under("crates/") if path.endswith(".rs") and (ROOT / path).exists()]
    if rust:
        fixes.append(("format", ["rustfmt", "--edition", "2024", *rust]))
    if any(path.endswith(("Cargo.toml", "Cargo.lock")) for path in paths):
        for manifest in ("Cargo.toml", "native/linux/Cargo.toml"):
            fixes.append((f"{manifest.removesuffix('.toml')}.lock",
                          ["cargo", "metadata", "--quiet", "--format-version", "1", "--manifest-path", manifest]))
    if under(*GENERATOR_INPUTS) and not all(map(native_script_or_test, paths)):
        # The native writer covers every shell binding and catalogue lookup.
        # A mixed edit can also change schemas, CLI help or assistant tools.
        native_only = all(path.startswith("native/") for path in paths)
        fixes.append(("generated files", GENERATE_NATIVE if native_only else GENERATE))
    # Always the whole workspace: naming one crate gives Cargo another set of
    # features, and it compiles every outside package again.
    if under("crates/", *DEPENDENCIES):
        steps.append(("lint", ["cargo", "clippy", "--quiet", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"]))
    if chosen := tests(paths, quick):
        # Catalogue and declared_actions live in the library, parity, command_line and design_scale in engine.
        targets = ["--lib", "--test", "engine"] if chosen == LISTS else []
        steps.append(("tests", [*NEXTEST, *targets, "--max-fail", "5",
                                "--status-level", "fail", "--final-status-level", "none", "--show-progress", "none",
                                "--no-tests", "pass", "-E", chosen]))
    steps.extend(script_checks(under("scripts/")))
    if under("website/"):
        steps.append(("website", ["node", "website/build.mjs"]))
    if quick:
        return fixes, steps, devices
    if under("plugins/word/"):
        devices.append("Word pane: open it in real Word on Windows and Mac (docs/release-test.md section 3)")
    if under(*AREAS["plugins::google_docs"][1]):
        devices.append("Google Docs: use a throwaway account in Chrome on Mac, Windows and Ubuntu "
                       "for the connection, citation, Undo and copy checks (plugins/google-docs/README.md)")
    for app in APPS:
        if not app_needs(app, paths):
            continue
        if app != system:
            devices.append(f"{app} app: run scripts/dev.sh verify there")
            continue
        steps.append((f"{app} app tests", ["bash", "scripts/dev.sh", "check", "native"]))
        # GTK ends with the same try. Windows just built and checked its bundle.
        # Mac tests build a test target, so the try still needs the app.
        if app == "windows":
            steps.append(("windows app", ["bash", "scripts/dev.sh", "try", "--built"]))
        elif app == "macos":
            steps.append(("macos app", ["bash", "scripts/dev.sh", "try"]))
    return fixes, steps, devices


NOISE = re.compile(r"\s*(running \d+ tests?|test result: .*|test .* \.\.\. FAILED|failures:|stdout ─+|stderr ─+|─+|"
                   r"(Compiling|Checking|Finished|Downloaded|Downloading|Cancelling|Summary|Blocking|Nextest run) .*|"
                   r"note: run with `RUST_BACKTRACE.*|PASS .*|error: test run failed)?\s*")


def apart(lines, width=300):
    """Lines cut to a width; an assertion's long left and right start just before they differ."""
    shown = [line[:width] for line in lines]
    for at, (left, right) in enumerate(zip(lines, lines[1:])):
        if left.lstrip().startswith("left: ") and right.lstrip().startswith("right: ") and max(len(left), len(right)) > width:
            (left, a), (right, b) = (line.split(": ", 1) for line in (left, right))
            same = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            start = max(0, same - 60)
            shown[at:at + 2] = [f"{side}: {'... ' if start else ''}{text[start:start + width]}"
                                for side, text in ((left, a), (right, b))]
    return shown


def failure(log, limit=40):
    """The start of what went wrong, without what every run prints."""
    lines = re.sub(r"\x1b\[[0-9;]*m", "", log.read_text(encoding="utf-8", errors="replace")).splitlines()
    failed = sorted({match[1] for line in lines if (match := re.match(r"\s+(?:FAIL|TIMEOUT|SIG\w+) \[.*\] .*\S+ (\S+)$", line))})
    told = apart([line for line in lines if not NOISE.fullmatch(line) and line.strip() not in failed])
    for line in told[:limit]:
        print("   ", line)
    if len(told) > limit:
        print(f"    ... {len(told) - limit} more lines in {log.relative_to(ROOT).as_posix()}")
    if failed:
        names = " + ".join(f"test(={name})" for name in failed)
        print(f"    Run only these again: scripts/dev.sh check tests -E '{names}'")


def stop(process):
    """End a check that hangs with everything it started, and say what was still running."""
    if os.name == "nt":
        subprocess.run(["taskkill", "/pid", str(process.pid), "/t", "/f"], capture_output=True)
        return []
    rows = [line.split(None, 2) for line in
            subprocess.check_output(["ps", "-axo", "pid=,ppid=,args="], text=True, errors="replace").splitlines()]
    tree = [str(process.pid)]
    for parent in tree:
        tree += [pid for pid, of, *_ in rows if of == parent]
    for pid in tree:
        with suppress(ProcessLookupError):
            os.kill(int(pid), signal.SIGKILL)
    parents = {of for _, of, *_ in rows}
    return [" ".join(args) for pid, _, *args in rows if pid in tree and pid not in parents]


def finish(command, limit=None, **options):
    """The exit code, or None once the time is up. Builds and tests give way to what a person or a try has in front."""
    limit = limit or LIMIT
    if command[0] == "cargo" and os.name == "nt":
        options["creationflags"] = subprocess.BELOW_NORMAL_PRIORITY_CLASS
    elif command[0] == "cargo":
        command = ["nice", "-n", "10", *command]
    with subprocess.Popen(command, **options) as process:
        try:
            return process.wait(limit)
        except subprocess.TimeoutExpired:
            print(f"Stopped after {limit / 60:.0f} minutes. Still running:", *stop(process) or [shlex.join(command)], sep="\n    ")
            return None


def check(command, **options):
    if command in (GENERATE, GENERATE_NATIVE) or command[:2] in (["cargo", "clippy"], ["cargo", "nextest"]):
        return build_turn.run(command, finish, **options)
    return finish(command, **options)


def run(name, command):
    """One line when it works. True, False, or None when the desktop was in use."""
    LOGS.mkdir(parents=True, exist_ok=True)
    log = LOGS / f"{name.replace(' ', '-').replace('/', '-')}.log"
    start = monotonic()
    # On Windows, CreateProcess searches System32 for bash.exe before PATH.
    # Use the Bash on PATH so Git Bash checks keep running under Git Bash.
    if command[0] == "bash":
        command = [shutil.which("bash") or "bash", *command[1:]]
    with log.open("wb") as file:
        code = check(command, cwd=ROOT, stdout=file, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    took = f"{monotonic() - start:.0f}s"
    if code == 2 and name.endswith(" app"):
        print(f"--    {name}: not run, the desktop is in use")
        return None
    counted = re.search(r"(\d+) tests? run", log.read_text(encoding="utf-8", errors="replace"))
    print(f"{'ok   ' if code == 0 else 'FAILED'} {name} {f'({counted[1]}) ' if counted else ''}{took}", flush=True)
    if code != 0:
        failure(log)
    return code == 0


def still_needs(devices):
    """Said at every run, so a pass is never taken for the whole check."""
    for line in devices:
        print("Still needs a device:", line)


def main(argv):
    options = {arg for arg in argv if arg.startswith("--")}
    if unknown := options - {"--quick", "--dry-run", "--push", "--needs-macos", "--needs-swift", "--needs-tests"}:
        sys.exit(f"Unknown option: {' '.join(unknown)}")
    push = "--push" in options
    quick = push or "--quick" in options
    base = next((arg for arg in argv if arg not in options), "origin/main")
    system = {"Darwin": "macos", "Windows": "windows"}.get(platform.system(), "linux")
    if os.environ.get("MSYSTEM"):
        system = "windows"
    try:
        start = git("merge-base", "--", base, "HEAD").strip()
        before = tree()
        paths = between(start, before)
        # A quick check must not evict the slow app checks for the same tree.
        cache = "ibis-verified-quick" if quick else "ibis-verified"
        passes = ROOT / git("rev-parse", "--git-path", cache).strip()
    except (subprocess.CalledProcessError, OSError) as error:
        detail = os.fsdecode(getattr(error, "stderr", None) or b"").strip() or error
        print(f"Cannot detect changes since {base!r}: {detail}", file=sys.stderr)
        return 1
    if "--needs-macos" in options:
        print(str(app_needs("macos", paths)).lower())
        return 0
    if "--needs-swift" in options:
        print(str(swift_needs(paths, start)).lower())
        return 0
    if "--needs-tests" in options:
        print(str(tests_needed(paths)).lower())
        return 0
    if not paths:
        print("Nothing changed since", base)
        return 0
    fixes, steps, devices = plan(paths, system, quick)
    if push:
        fixes, steps = [fix for fix in fixes if fix[0] != "generated files"], []
    if "--dry-run" in options:
        for name, command in fixes + steps:
            print(f"{name}: {shlex.join(command)}")
        still_needs(devices)
        return 0
    known = json.loads(passes.read_text()) if passes.exists() else {}
    scope = dict(base=start, system=system, quick=quick, fixes=[list(fix) for fix in fixes],
                 steps=[list(step) for step in steps])
    if known == dict(tree=before, **scope):
        print("Already passed, and nothing changed since.")
        still_needs(devices)
        return 0

    for name, command in fixes:
        if not run(name, command):
            return 1
    checked = tree()
    if fixed := between(before, checked):
        print("Put right:", ", ".join(fixed))
        if push:
            print("Commit these and push again.")
            return 1
    left = False
    for name, command in steps:
        result = run(name, command)
        if result is False:
            return 1
        left |= result is None
    if not left and not push:
        passes.write_text(json.dumps(dict(tree=checked, **scope)))
    still_needs(devices)
    if not steps and not fixes and not push:
        print("No automated checks selected for these changes.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
