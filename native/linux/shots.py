"""Capture the shared review states or This Document in GTK under X11.

Run under xvfb-run and dbus-run-session with Openbox, xdotool and ImageMagick's import:
    python3 native/linux/shots.py target/debug/ibis-gtk OUT_DIR
Each state opens in a fresh, invented profile and is saved as OUT_DIR/{light,dark}/ID.png.
"""
import argparse
import importlib.util
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

spec = importlib.util.spec_from_file_location("check_picker", Path(__file__).with_name("check-picker.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
pyatspi = check.pyatspi
REVIEW = json.loads((check.ROOT / "fixtures/review-scenarios.json").read_text())
# Quick Look has no GTK counterpart.
MAC_ONLY = {"peek"}
HOME = {"id": "home"}


def settle():
    # Results, previews and transitions finish well within this; screenshots need no exact moment.
    time.sleep(1.2)


def replace_query(text):
    check.key("ctrl+a")
    check.type_text(text) if text else check.key("BackSpace")


def open_home_document(binary, environment, app, picker, desktop, document):
    check.output("gapplication", "action", check.output(binary, "--application-id"), "ibis-window",
                 env=environment)
    window = check.wait(lambda: next((found for found in check.output(
        "xdotool", "search", "--onlyvisible", "--pid", str(app.pid)).split() if found != picker), None),
        "the Ibis Home window did not open")
    choose = check.say("home-choose-document")
    frame = check.wait(lambda: next((node for node in check.walk(desktop)
                                    if node.getRole() == pyatspi.ROLE_FRAME and check.named(node, choose)), None),
                       "the Home document chooser was absent")
    check.click(frame, choose)
    check.wait(lambda: check.output("xdotool", "getactivewindow", "getwindowname") == choose.rstrip("…"),
               "the GTK file dialog did not open")
    check.key("ctrl+l")
    check.type_text(str(document))
    check.key("Return")
    check.wait(lambda: check.named(frame, document.name), "the invented manuscript did not open")
    check.click(frame, check.say("home-check-document"))
    finding = check.say("home-check-missing", key="clouds2052")
    check.wait(lambda: check.named(frame, finding), "the check did not report missing citation clouds2052", seconds=30)
    return window


def capture(binary, scenario, appearance, out):
    with tempfile.TemporaryDirectory(prefix="ibis-gtk-shots-") as profile:
        environment = check.isolated_environment(profile)
        subprocess.run([binary.with_name("ibis"), "settings", "set", "appearance", appearance],
                       env=environment, check=True, stdout=subprocess.DEVNULL)
        library = {
            "ready": [check.ROOT / REVIEW["fixture"]],
            "missing": [Path(profile) / "Moved library.csljson"],
            "none": [],
        }[scenario.get("library", "ready")]
        if scenario == HOME:
            fixtures = check.ROOT / "fixtures/manuscripts"
            document = Path(profile) / "lanterns.qmd"
            bibliography = document.with_name("References.bib")
            shutil.copyfile(fixtures / document.name, document)
            shutil.copyfile(fixtures / "lanterns.bib", bibliography)
            library = [bibliography]
        with subprocess.Popen([binary, *library], env=environment) as app:
            try:
                window = check.wait(lambda: check.output("xdotool", "search", "--onlyvisible", "--pid", str(app.pid)),
                                    "no Ibis window opened").splitlines()[0]
                check.output("xdotool", "windowactivate", "--sync", window)
                desktop = pyatspi.Registry.getDesktop(0)
                if scenario == HOME:
                    window = open_home_document(binary, environment, app, window, desktop, document)
                elif scenario.get("library") == "ready":
                    frame = check.wait(lambda: check.named(desktop, "Ibis", pyatspi.ROLE_FRAME), "the picker was absent")
                    check.wait(lambda: (search := check.named(frame, check.say("picker-search-label")))
                               and search.getState().contains(pyatspi.STATE_FOCUSED), "Search did not take focus")
                    for term in scenario.get("add", []):
                        replace_query(term)
                        settle()
                        check.key("shift+Return")
                    if "add" in scenario:
                        replace_query("")
                    for query in scenario.get("queries", [scenario.get("query", "")]):
                        replace_query(query)
                        settle()
                    if "formatQuery" in scenario:
                        check.open_format_control(check.wait(lambda: check.named(frame, "Format, APA"), "no Format control"))
                        settle()
                        check.type_text(scenario["formatQuery"])
                    if "actionQuery" in scenario:
                        check.type_text(">" + scenario["actionQuery"])
                if scenario["id"].startswith("settings"):
                    check.output("gapplication", "action", check.output(binary, "--application-id"), "settings",
                                 env=environment)
                    title = check.say("shortcuts-command-settings")
                    picker = window
                    window = check.wait(lambda: [found for found in check.output(
                        "xdotool", "search", "--onlyvisible", "--pid", str(app.pid), "--name", f"^{title}$").split()
                        if found != picker], "Settings did not open")[-1]
                settle()
                picture = out / appearance / f"{scenario['id']}.png"
                picture.parent.mkdir(parents=True, exist_ok=True)
                check.output("import", "-window", window, str(picture))
                print(f"{appearance}/{scenario['id']}.png")
            finally:
                if daemon := check.daemon_pid(environment["XDG_RUNTIME_DIR"]):
                    os.kill(daemon, signal.SIGTERM)
                if app.poll() is None:
                    app.terminate()
                    app.wait(timeout=5)


if __name__ == "__main__":
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        raise SystemExit("Run under xvfb-run and dbus-run-session.")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--only", nargs="+", metavar="ID", help="capture only these review states")
    args = parser.parse_args()
    scenarios = [scenario for scenario in REVIEW["scenarios"] if scenario["id"] not in MAC_ONLY]
    if args.only:
        scenarios.append(HOME)
        unknown = set(args.only) - {scenario["id"] for scenario in scenarios}
        if unknown:
            parser.error("unknown GTK review states: " + ", ".join(sorted(unknown)))
        scenarios = [scenario for scenario in scenarios if scenario["id"] in args.only]
    failed = []
    with subprocess.Popen(["openbox"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as wm:
        try:
            check.wait(lambda: "window id #" in check.output("xprop", "-root", "_NET_SUPPORTING_WM_CHECK"),
                       "Openbox did not start")
            for scenario in scenarios:
                for appearance in ("light", "dark"):
                    try:
                        capture(args.binary.resolve(), scenario, appearance, args.out.resolve())
                    except (AssertionError, subprocess.SubprocessError) as error:
                        failed.append(f"{appearance}/{scenario['id']}: {error}")
        finally:
            wm.terminate()
    if failed:
        sys.exit("Not captured:\n" + "\n".join(failed))
