#!/usr/bin/env python3
"""Qualify the installed Mac picker with invented TextEdit and Terminal input."""
import argparse
from contextlib import nullcontext, suppress
from contextvars import ContextVar
import json
import math
import os
from pathlib import Path
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
sys.path.insert(0, str(Path(__file__).resolve().parent))
from native_test_settings import SettingsDirectory
from native_evidence import (ACTIVE, BundleError, Evidence, collect_metadata, failure,
                             observe_native, recording, unavailable)

class Unavailable(RuntimeError):
    def __init__(self, message, code="native-session"):
        super().__init__(message)
        self.code = code

WAIT_DEADLINE = ContextVar("native_wait_deadline", default=None)

def claim_settings(candidate):
    try:
        return SettingsDirectory(candidate)
    except FileExistsError:
        raise Unavailable("Use a disposable desktop account without existing Ibis settings", "disposable-settings") from None

CLIPBOARD_SENTINEL = "Ibis native smoke clipboard sentinel"

def prime_clipboard(native):
    native.set_clipboard(CLIPBOARD_SENTINEL)
    assert native.clipboard() == CLIPBOARD_SENTINEL, "Native clipboard sentinel could not be established"

SYNTHETIC_EDITOR_SCRIPT = """import os, sys, tty
with open(sys.argv[1], "ab", buffering=0) as received:
    if len(sys.argv) > 2:
        tty.setraw(sys.stdin.fileno())
        print(chr(27) + "]0;" + sys.argv[3] + chr(7), end="", flush=True)
        with open(sys.argv[2], "x", encoding="ascii") as ready:
            print(os.getpid(), file=ready)
    else:
        tty.setcbreak(sys.stdin.fileno())
    while chunk := os.read(sys.stdin.fileno(), 4096):
        received.write(chunk)
"""

def wait_for(predicate, description, timeout=20, *, interval=.1, deadline=None):
    # Source locations are stable IDs within the recorded harness hash. Never
    # serialize descriptions: callers may interpolate desktop observations.
    parent = WAIT_DEADLINE.get()
    if deadline is None:
        deadline = time.monotonic() + timeout
    deadline = min(deadline, parent if parent is not None else math.inf)
    token = WAIT_DEADLINE.set(deadline)
    # Nested observations share the guard and never record polling frequency.
    trace = nullcontext() if parent is not None else recording("request", f"wait-{sys._getframe(1).f_lineno}")
    try:
        with trace:
            while time.monotonic() < deadline:
                result = predicate()
                if result:
                    return result
                time.sleep(min(interval, max(0, deadline - time.monotonic())))
            raise AssertionError(f"Timed out: {description}")
    finally:
        WAIT_DEADLINE.reset(token)

JOURNEY_LIBRARY = """@article{journey2026, author = {Example, Ada}, title = {An invented journey through citation},
  journal = {Journal of Tests}, year = {2026}}
@article{decoy2025, author = {Sample, Ben}, title = {A decoy about sleep}, year = {2025}}
@article{other2024, author = {Other, Cy}, title = {Another reference on memory}, year = {2024}}
"""

JOURNEY_QUERY = "invented journey"

JOURNEY_TITLE = "An invented journey through citation"

JOURNEY_DOCUMENT = "As shown in invented journey, sleep matters.\n"

JOURNEY_CITATION = "(Example, 2026)"  # The plain text of the formatted copy.

JOURNEY_PASTED = "As shown in (Example, 2026), sleep matters.\n"

COPIED_HINT = "Copied. Ibis couldn\u2019t confirm where the text would go. Press ⌘V to paste."

NATIVE_MAC_IDENTIFIER = "com.ibiscite.ibis.native"

def journey_settings(shortcut):
    """The settings the journey starts from. The native Mac app is told the
    chord the journey presses, so the journey never depends on the default of
    the build under test: an installed Nightly can predate a default change."""
    return json.dumps({"schema_version": 2, "update_checks": False, "paste": True,
                       "shortcut": {"macos": shortcut}}).encode()

PASTED_NOTICE = "Pasted in APA"

TERMINAL_NOTICE = "Copied. Not pasted into a terminal. Press ⌘V to paste."

COLLECTOR_TITLE = "ibis-journey-collector"

ANOTHER_IBIS = "Quit every Ibis, the installed one included, before the journey; it answers the same shortcut"

def shows(strings, text):
    """Whether text is shown, also when highlighting splits it into pieces."""
    return text in strings or text in "".join(strings) or text in " ".join(strings)

class MacOS:
    """TextEdit, Terminal and Ibis through Accessibility and posted keys.

    Needs this terminal to have Accessibility access. Reads only TextEdit's
    one text area and Ibis's own windows, and types only into Ibis."""

    name, terminal = "TextEdit", "Terminal"
    reads_selection = True  # Ibis opens with the selected words as the search.
    select_all = "super+a"
    pasted, pasted_citation = JOURNEY_PASTED, JOURNEY_CITATION
    pasted_notice, terminal_notice, copied_hint = PASTED_NOTICE, TERMINAL_NOTICE, COPIED_HINT

    @staticmethod
    def preflight():
        if running("TextEdit"):
            raise Unavailable("Quit TextEdit before the journey; it opens its own invented document", "native-session")
        if running("IbisNative") or running("ibis-desktop"):
            raise Unavailable(ANOTHER_IBIS, "disposable-settings")

    def __init__(self, folder):
        self.picker_title = "Ibis, citation picker"
        if not shutil.which("swiftc"):
            raise Unavailable("The macOS journey needs swiftc (Xcode Command Line Tools)", "native-driver")
        self.helper_path = folder / "journey-helper"
        source = Path(__file__).resolve().parent / "macos-journey.swift"
        try:
            subprocess.run(["swiftc", "-O", str(source), "-o", str(self.helper_path)], check=True,
                           capture_output=True, timeout=300)
        except (subprocess.SubprocessError, OSError):
            raise Unavailable("The macOS journey helper could not be built", "native-driver") from None
        if not self.helper("trusted")["accessibility"]:
            raise Unavailable("Give this terminal Accessibility access in System Settings > Privacy & Security", "accessibility-driver")
        self.app = None  # The Ibis process, set by the journey.
        self.last_picker = self.last_shown = None
        self.started_terminal = not running("Terminal")
        self.started_textedit = False
        self.collector = self.editor = None
        self.facts = {}

    def helper(self, *arguments):
        result = subprocess.run([str(self.helper_path), *map(str, arguments)], capture_output=True, text=True, timeout=20)
        try:
            answer = json.loads(result.stdout)
        except ValueError:
            raise RuntimeError("macOS journey helper gave no answer") from None
        if result.returncode or "error" in answer:
            raise RuntimeError(f"macOS journey helper refused: {answer.get('error', 'unknown')}")
        return answer

    def key(self, chord):
        *modifiers, name = chord.split("+")
        names = {"super": "cmd", "ctrl": "ctrl", "shift": "shift", "alt": "alt"}
        self.helper("key", name.lower(), *(names[modifier] for modifier in modifiers))

    def text(self, text):
        self.helper("type", text)

    def ibis_focused(self, value=None):
        """The picker is on screen and the system's focus is Ibis's search field.

        Keys are posted only after this, so they cannot reach another app."""
        picker = self.helper("picker", self.app.pid)
        self.last_picker = {"onscreen": self.picker_title in picker["onscreen"], "role": picker["role"],
                            "search": picker["label"] == "Search references",
                            "system_focus_is_ibis": picker["system_pid"] == self.app.pid,
                            "value_matches": value is None or picker["value"] == value}
        return all(self.last_picker[key] for key in ("onscreen", "search", "system_focus_is_ibis", "value_matches"))

    def ibis_strings(self):
        return self.helper("strings", self.app.pid)["strings"]

    def textedit_paste_offer(self):
        strings = self.ibis_strings()
        if shows(strings, "Paste into TextEdit"):
            return "paste"
        if not shows(strings, "Copy Citation"):
            return "unknown"
        reasons = {
            "Ibis needs Accessibility access to paste safely.": "accessibility-required",
            "Ibis needs your OK to paste.": "paste-permission-required",
            "Ibis replaces only text it showed you.": "selection-not-shown",
            "The target app or window changed.": "target-changed",
            "Automatic paste is unavailable in this app.": "copy-only",
        }
        return next((reason for message, reason in reasons.items() if message in strings), "copy")

    def picker_onscreen(self):
        return self.picker_title in self.helper("picker", self.app.pid)["onscreen"]

    def notice_onscreen(self):
        return "Ibis notice" in self.helper("picker", self.app.pid)["onscreen"]

    def ibis_shows(self, text):
        strings = self.ibis_strings()
        self.last_shown = {"strings": len(strings), "whole": text in strings,
                           "pieces": [word in " ".join(strings) for word in text.split()]}
        return shows(strings, text)

    def clipboard(self, *, timeout=20):
        return subprocess.run(["pbpaste"], capture_output=True, text=True, check=True, timeout=timeout).stdout

    def set_clipboard(self, text):
        subprocess.run(["pbcopy"], input=text, text=True, check=True, timeout=20)

    def front(self):
        return self.helper("front")

    def open_document(self, document):
        subprocess.run(["open", "-a", "TextEdit", str(document)], check=True, timeout=30)
        self.started_textedit = True
        def textedit():
            front = self.front()
            return front if front["bundle"] == "com.apple.TextEdit" else None
        wait_for(textedit, "TextEdit in front with the invented document")
        self.editor = textedit()["pid"]
        wait_for(lambda: self.document().get("text") == JOURNEY_DOCUMENT, "TextEdit shows the invented document")

    def document(self):
        return self.helper("document", self.editor)

    def select(self, start, length):
        self.helper("select", self.editor, start, length)

    def document_in_front(self):
        return self.front()["bundle"] == "com.apple.TextEdit"

    def open_collector(self, folder, received):
        title = f"{COLLECTOR_TITLE}-{folder.name}"
        script = folder / f"{title}.command"
        ready = folder / "collector-ready"
        self.collector_arguments = [str(received), str(ready), title]
        arguments = shlex.join([sys.executable, "-c", SYNTHETIC_EDITOR_SCRIPT, *self.collector_arguments])
        script.write_text(f"#!/bin/sh\nexec {arguments}\n", encoding="utf-8")
        script.chmod(0o700)
        subprocess.run(["open", "-a", "Terminal", str(script)], check=True, timeout=30)
        self.collector = script

        def ready_pid():
            if not ready.is_file():
                return None
            record = ready.read_text(encoding="ascii")
            if record.endswith("\n") and record.strip().isdecimal():
                return int(record)

        self.collector_pid = wait_for(ready_pid, "the Terminal collector enters raw mode")

        def send_control_key():
            self.require_live_collector()
            front = self.front()
            return front["bundle"] == "com.apple.Terminal" and self.helper("collector-key", front["pid"], title)["posted"]

        wait_for(send_control_key, "the focused Terminal collector receives its control key")

        def observed_baseline():
            data = received.read_bytes()
            return data if data == b"z" else None

        baseline = wait_for(observed_baseline, "the Terminal collector records exactly its control key")
        self.require_live_collector()
        return baseline

    def require_live_collector(self):
        process = subprocess.run(["ps", "-ww", "-p", str(self.collector_pid), "-o", "state=,command="],
                                 capture_output=True, text=True, timeout=10)
        fields = process.stdout.strip().split(maxsplit=1)
        # Darwin ps escapes newlines, and framework Python can replace its launcher executable.
        code = SYNTHETIC_EDITOR_SCRIPT.replace("\n", r"\012")
        expected = " -c " + code + " " + " ".join(self.collector_arguments)
        assert (process.returncode == 0 and len(fields) == 2 and fields[0][0] not in "TZ"
                and fields[1].endswith(expected)), "The exact Terminal collector is no longer reading"

    def close(self):
        if self.collector:
            subprocess.run(["pkill", "-f", self.collector.stem], capture_output=True, timeout=10)
            terminal = subprocess.run(["pgrep", "-x", "Terminal"], capture_output=True, text=True, timeout=10).stdout.split()
            if self.started_terminal:
                subprocess.run(["pkill", "-x", "Terminal"], capture_output=True, timeout=10)
            elif terminal:
                self.helper("close", terminal[0], self.collector.stem)
        if self.started_textedit:
            subprocess.run(["pkill", "-x", "TextEdit"], capture_output=True, timeout=10)

class MacApp:
    """An Ibis process: started directly from an executable, or on macOS
    through LaunchServices from a bundle, so a bundle is its own paste-permission owner."""

    def __init__(self, path, library, log, profile=None):
        self.bundle = path if path.suffix == ".app" else None
        self.profile = profile
        # Ibis's own fixed-stage paste diagnostics, kept beside the evidence.
        environment = {"IBIS_LIBRARY": str(library), "IBIS_MAC_PASTE_DIAGNOSTICS": "1"}
        arguments = []
        launch_env = f"IBIS_LIBRARY={library}"
        if profile is not None:
            environment["IBIS_CONFIG_DIR"] = str(profile)
            launch_env = f"IBIS_CONFIG_DIR={profile}"
            arguments = ["--file", str(library), "--show"]
        if self.bundle:
            self.marker = str(app_executable(path).resolve())
            launch = ["open", "-n", "--env", launch_env, str(path)]
            if arguments:
                launch.extend(["--args", *arguments])
            subprocess.run(launch, check=True, timeout=30)
            self.process = None
            wait_for(lambda: self.running(), "Ibis started through LaunchServices")
            self.pid = self.running()[0]
        else:
            self.process = subprocess.Popen([str(path.resolve()), *arguments], env=dict(os.environ, **environment),
                                            stdout=log, stderr=log)
            self.pid = self.process.pid

    def running(self):
        ps = subprocess.run(["ps", "-axww", "-o", "pid=,args="], capture_output=True, text=True, check=True, timeout=10)
        rows = (line.split(None, 1) for line in ps.stdout.splitlines())
        return [int(parts[0]) for parts in rows if len(parts) == 2
                and (parts[1] == self.marker or parts[1].startswith(self.marker + " "))]

    def require_single_instance(self):
        assert self.running() == [self.pid], "Bundled toggle must keep exactly the original native app process"

    def toggle(self):
        assert self.bundle is not None and self.profile is not None, "Bundled toggle requires the staged native .app"
        bundled = self.bundle / "Contents/MacOS/ibis"
        environment = dict(os.environ, IBIS_CONFIG_DIR=str(self.profile))
        with subprocess.Popen([str(bundled), "toggle", "--json"], stdout=subprocess.PIPE, env=environment,
                              stderr=subprocess.DEVNULL, text=True) as command:
            try:
                def answered():
                    self.require_single_instance()
                    return command.poll() is not None

                wait_for(answered, "the installed app acknowledges bundled toggle", timeout=15, interval=.05)
                assert command.returncode == 0, f"Bundled ibis toggle failed with exit {command.returncode}"
                assert json.load(command.stdout) == {"ibis": 1, "ok": True, "data": {"toggled": True}}, (
                    "Bundled ibis toggle did not report an acknowledged request"
                )
            finally:
                if command.poll() is None:
                    command.kill()

    def poll(self):
        if self.process:
            return self.process.poll()
        return None if self.pid in self.running() else 0

    def stop(self):
        if self.bundle and self.profile is not None:
            # A failed one-process check can leave several copies of this
            # exact staged executable. The path match excludes other installs.
            def signal_staged(signum):
                for pid in self.running():
                    with suppress(ProcessLookupError):
                        os.kill(pid, signum)

            signal_staged(signal.SIGTERM)
            try:
                wait_for(lambda: not self.running(), "the staged native app processes stop", timeout=10)
            except AssertionError:
                signal_staged(signal.SIGKILL)
                wait_for(lambda: not self.running(), "the staged native app processes exit", timeout=10)
            return
        if self.poll() is not None:
            return
        if self.process:
            self.process.terminate()
        else:
            os.kill(self.pid, signal.SIGTERM)
        try:
            wait_for(lambda: self.poll() is not None, "Ibis stopped", timeout=10)
        except AssertionError:
            if self.process:
                self.process.kill()
            else:
                os.kill(self.pid, signal.SIGKILL)

def app_executable(path):
    """The file whose hash the evidence records: the bundle's executable."""
    if path.suffix != ".app":
        return path
    import plistlib
    with (path / "Contents/Info.plist").open("rb") as info:
        return path / "Contents/MacOS" / plistlib.load(info)["CFBundleExecutable"]

def running(name):
    return subprocess.run(["pgrep", "-x", name], capture_output=True, timeout=10).returncode == 0

def journey_main(args):
    return evidence_main(args, _journey_main, "native-journey")

def _journey_main(args):
    args.output.mkdir(parents=True, exist_ok=True)
    system = platform.system()
    report = {"platform": system, "scenario": "native-journey", "status": "failed", "checks": []}
    native = app = owned_settings = temporary = log = None
    exit_code = 1

    def passed(name):
        report["checks"].append({"name": name, "status": "passed"})
        print(f"PASS {name}", flush=True)

    try:
        if system != "Darwin":
            raise Unavailable("The installed journey requires macOS", "native-session")
        if not app_executable(args.app).is_file():
            raise Unavailable("Build or install the app before the journey", "app-build")
        MacOS.preflight()
        temporary = tempfile.TemporaryDirectory(prefix="ibis-journey-")
        folder = Path(temporary.name).resolve()
        library = folder / "journey.bib"
        library.write_text(JOURNEY_LIBRARY, encoding="utf-8")
        document = folder / "journey.txt"
        document.write_bytes(JOURNEY_DOCUMENT.encode())  # LF on every system
        profile = folder / "profile"
        settings = profile / NATIVE_MAC_IDENTIFIER / "settings.json"
        owned_settings = claim_settings(settings)
        settings.write_bytes(journey_settings(args.shortcut))
        native = observe_native(MacOS(folder))
        editor, terminal = native.name, native.terminal

        log = (args.output / "startup-journey.log").open("w", encoding="utf-8")
        with recording("action", "launch-journey"):
            app = MacApp(args.app, library, log, profile)
        native.app = app
        # Ibis shows its picker once it starts; wait for the library, then hide it.
        wait_for(native.ibis_focused, "the first picker has the keyboard", timeout=60)
        native.key("Escape")
        wait_for(lambda: not native.picker_onscreen(), "Escape hides the first picker")
        passed("the app starts and Escape hides its first picker")

        with recording("action", "open-document"):
            native.open_document(document)
        start = JOURNEY_DOCUMENT.index(JOURNEY_QUERY)
        report["paste_attempts"] = 0
        while True:
            # Ibis copies instead when its last check before pasting cannot
            # finish in time, as on a busy runner. That safe copy, with the
            # document untouched and exactly the citation copied, earns one retry.
            report["paste_attempts"] += 1
            with recording("action", "select-placeholder"):
                native.select(start, len(JOURNEY_QUERY))
            assert native.document().get("selection") == [start, len(JOURNEY_QUERY)], f"{editor} did not select the placeholder"
            native.key(args.shortcut)
            selection_failure = None
            if native.reads_selection:
                try:
                    wait_for(lambda: native.ibis_focused(JOURNEY_QUERY), "the shortcut opens Ibis with the selection as its search")
                except AssertionError as error:
                    selection_failure = error
                    report["selection_at_timeout"] = native.last_picker
            if selection_failure:
                wait_for(native.ibis_focused, f"the shortcut opens Ibis from {editor}")
                native.key(native.select_all)
                native.text(JOURNEY_QUERY)
                wait_for(lambda: native.ibis_focused(JOURNEY_QUERY), "the search holds the typed query")
            wait_for(lambda: native.ibis_shows(JOURNEY_TITLE), "the invented reference is found")
            offer = native.textedit_paste_offer()
            report["textedit_paste_offer"] = offer
            if offer in {"accessibility-required", "paste-permission-required"}:
                raise Unavailable(f"The staged app reports {offer} for TextEdit.", "accessibility-driver")
            if selection_failure:
                raise selection_failure
            assert offer == "paste", "Ibis did not offer to paste into TextEdit"
            if report["paste_attempts"] == 1:
                passed(f"the shortcut opens the picker from {editor} and searches the selection" if native.reads_selection
                       else f"the shortcut opens the picker from {editor} and finds the typed query")
            prime_clipboard(native)
            native.key("Return")
            seen = {"shown": False, "words": set()}
            def pasted():
                return native.document().get("text") == native.pasted
            try:
                wait_for(pasted, f"the citation replaces the selection in {editor}", timeout=15)
                break
            except AssertionError:
                text = native.document().get("text", "")
                report["paste_failure"] = {"document_unchanged": text == JOURNEY_DOCUMENT,
                                           "citation_in_document": native.pasted_citation in text,
                                           "copied_exactly": native.clipboard() == native.pasted_citation,
                                           "notice_shown": seen["shown"], "notice_words": sorted(seen["words"])}
                safe_copy = (report["paste_failure"]["document_unchanged"] and report["paste_failure"]["copied_exactly"]
                             and seen["words"] <= {native.copied_hint})
                if not safe_copy or report["paste_attempts"] == 2:
                    raise AssertionError(f"{editor} did not end up with exactly the chosen citation; notice: "
                                         + ("; ".join(sorted(seen["words"])) or "not read")) from None
                wait_for(lambda: not native.notice_onscreen(), "the notice goes away", timeout=15)
                wait_for(native.document_in_front, f"{editor} in front again")
        wrong = seen["words"] - {native.pasted_notice}
        assert not wrong, "The notice did not say it pasted: " + "; ".join(sorted(wrong))
        report["pasted_notice_read"] = native.pasted_notice in seen["words"]
        wait_for(lambda: not native.notice_onscreen(), "the notice goes away", timeout=15)
        assert native.document().get("text") == native.pasted, f"{editor} changed again after the paste: pasted more than once"
        passed(f"Enter pastes exactly the chosen citation into {editor}, once")

        # Refusal: a terminal runs pasted text as commands, so Ibis only copies.
        received = folder / "received"
        received.touch()
        with recording("action", "open-terminal"):
            terminal_baseline = native.open_collector(folder, received)
        passed(f"the focused {terminal} collector records its single control key")

        def terminal_unchanged():
            actual = received.read_bytes()
            native.require_live_collector()
            return actual == terminal_baseline

        native.key(args.shortcut)
        wait_for(native.ibis_focused, f"the shortcut opens Ibis from {terminal}")
        native.key(native.select_all)
        native.text(JOURNEY_QUERY)
        wait_for(lambda: native.ibis_focused(JOURNEY_QUERY), "the search holds the typed query")
        wait_for(lambda: native.ibis_shows(JOURNEY_TITLE), "the invented reference is found again")
        prime_clipboard(native)
        native.key("Return")
        seen = {"shown": False, "words": set()}
        def copied():
            return native.clipboard() == JOURNEY_CITATION
        try:
            wait_for(copied, "the copied citation", timeout=15)
        except AssertionError:
            clipboard = native.clipboard()
            report["terminal"] = {"clipboard": "expected" if clipboard == JOURNEY_CITATION else
                                  "sentinel" if clipboard == CLIPBOARD_SENTINEL else "other",
                                  "notice_shown": seen["shown"], "notice_words": sorted(seen["words"])}
            reason = "the citation copied"
            raise AssertionError(f"{terminal} did not get exactly {reason}") from None
        wrong = seen["words"] - {native.terminal_notice}
        assert not wrong, "The notice did not give the terminal reason: " + "; ".join(sorted(wrong))
        report["terminal_notice_read"] = native.terminal_notice in seen["words"]
        wait_for(lambda: not native.notice_onscreen(), "the notice goes away", timeout=15)
        assert terminal_unchanged(), "Ibis typed or pasted into the terminal"
        passed("a terminal gets exactly the citation copied and no keystrokes")

        wait_for(lambda: not native.picker_onscreen(), "the picker is hidden before bundled toggle")
        for action, visible in (("open", True), ("hide", False), ("reopen", True)):
            app.require_single_instance()
            with recording("action", f"bundled-toggle-{action}"):
                app.toggle()
            if visible:
                wait_for(native.ibis_focused, f"bundled toggle can {action} and focus the picker")
            else:
                wait_for(lambda: not native.picker_onscreen(), "bundled toggle can hide the picker")
            app.require_single_instance()
        assert terminal_unchanged(), "Bundled toggle sent keystrokes to the terminal"
        assert native.clipboard() == JOURNEY_CITATION, "Bundled toggle changed the copied citation"
        passed("bundled toggle opens, hides and reopens the picker in the same native app process")
        report["status"], exit_code = "passed", 0
    except Unavailable as error:
        unavailable(error.code)
        report.update(status="unavailable", reason=str(error))
        exit_code = 2
    except (AssertionError, RuntimeError, ValueError, KeyError, TypeError, subprocess.SubprocessError, OSError) as error:
        failure(error)
        report["reason"] = str(error) if isinstance(error, AssertionError) else type(error).__name__
        if native:
            report["last_picker"] = native.last_picker  # Booleans and a role name only.
            report["last_shown"] = native.last_shown
            report["app_running"] = bool(app) and app.poll() is None
    finally:
        for cleanup in (app.stop if app else None, log.close if log else None, native.close if native else None,
                        owned_settings.close if owned_settings else None,
                        temporary.cleanup if temporary else None):
            try:
                if cleanup:
                    cleanup()
            except (OSError, subprocess.SubprocessError, RuntimeError, AssertionError) as error:
                failure(error, "cleanup")
                report.update(status="failed", reason="Journey cleanup failed")
                exit_code = 1
        if native:
            report.update(native.facts)
        print("NATIVE JOURNEY " + json.dumps(report), flush=True)
        (args.output / "journey.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return exit_code

def evidence_main(args, scenario, scenario_id):
    """Always persist the evidence manifest, including failures."""
    try:
        options = {"identifier": args.identifier, "shortcut": args.shortcut,
                   "skip_performance": False}
        fixtures = {"journey": JOURNEY_LIBRARY.encode(), "initial-document": JOURNEY_DOCUMENT.encode(),
                    "initial-settings": journey_settings(options["shortcut"])}
        recorder = Evidence(scenario_id, options,
                            collect_metadata(app_executable(args.app), fixtures, args.artifact_revision))
        recorder.finish(2)  # Validate all metadata/options before any native action.
    except BundleError as error:
        print(str(error), file=sys.stderr)
        return 1
    token = ACTIVE.set(recorder)
    exit_code = 1
    try:
        exit_code = scenario(args)
    except (KeyboardInterrupt, SystemExit) as error:
        # Interrupted waits record cancellation, and still leave a bundle.
        recorder.failure(error)
        exit_code = 1
    except Exception as error:
        # Includes failures during setup and cleanup.
        recorder.failure(error)
        if isinstance(error, BundleError):
            # BundleError messages are fixed evidence refusals, safe to show.
            print(f"FAIL: {error}", file=sys.stderr)
        exit_code = 1
    finally:
        ACTIVE.reset(token)
    try:
        bundle = recorder.finish(exit_code)
        recorder.write(args.output, bundle)
        return {"pass": 0, "fail": 1, "unavailable": 2}[bundle["result"]["outcome"]]
    except BundleError as error:
        print(str(error), file=sys.stderr)
        return 1

def revision(value):
    if not re.fullmatch("[0-9a-f]{40}", value):
        raise argparse.ArgumentTypeError("expected a 40-character commit SHA")
    return value

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--identifier", help="Bundle identifier, which names the settings folder")
    parser.add_argument("--shortcut", help="key chord; defaults to super+shift+y")
    parser.add_argument("--artifact-revision", type=revision,
                        help="An installed package: the commit its attestation names, recorded instead of this checkout's")
    parser.add_argument("--journey", action="store_true", help="run the installed Mac journey")
    args = parser.parse_args()
    if args.identifier is None:
        args.identifier = NATIVE_MAC_IDENTIFIER
    if args.shortcut is None:
        args.shortcut = "super+shift+y"
    return journey_main(args)


if __name__ == "__main__":
    sys.exit(main())
