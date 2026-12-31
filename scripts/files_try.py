#!/usr/bin/env python3
"""What the built command line does to files on this computer's own disk: scripts/dev.sh try files

These are tries that come again with every version, and that a test in the core can't make: a program that holds the
.bib open, one that is killed, several at once, and the rights of the folder. All files and names are invented."""
import os
import random
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from time import sleep, time

import native_check

WINDOWS = sys.platform == "win32"
SYSTEM = {"win32": "windows", "darwin": "mac"}.get(sys.platform, "linux")
ENTRY = "@article{{{key},\n  author = {{Moor, Ada}},\n  title = {{The {title} of DNA}},\n  year = {{{year}}}\n}}\n"


def entry(key, title="Lanterns", year=2020):
    return ENTRY.format(key=key, title=title, year=year)


class Lab:
    def __init__(self, ibis, home):
        self.ibis, self.home = ibis, home
        profile = home / "profile"
        profile.mkdir()
        (profile / ".ibis-test-profile").touch()
        runtime = home / "run"
        runtime.mkdir(mode=0o700)
        self.settings = profile / "com.ibiscite.ibis.nightly"
        self.env = dict(os.environ, IBIS_CONFIG_DIR=str(profile), IBIS_TEST_PROFILE="1", XDG_RUNTIME_DIR=str(runtime),
                        HOME=str(home), NO_COLOR="1", LC_ALL="C.UTF-8")
        self.count = 0

    def folder(self):
        self.count += 1
        # A space and letters outside ASCII, as in a person's own folders.
        made = self.home / f"Pápers {self.count}"
        made.mkdir()
        return made

    def start(self, *args):
        return subprocess.Popen([self.ibis, *map(str, args)], env=self.env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

    def run(self, *args):
        """The exit code and everything it said."""
        ran = self.start(*args)
        said = ran.communicate(timeout=120)[0].decode("utf-8")
        return ran.returncode, said

    def done(self, *args):
        code, said = self.run(*args)
        assert code == 0, f"{args}: {said}"
        return said

    def undo(self, said):
        """Take back the change that this answer names."""
        return self.run("undo", re.search(r"ibis (?:bib )?undo .*\b([0-9a-f]{64})", said)[1], "--yes")

    @staticmethod
    def rest():
        """Ibis's background process ends by itself, 10 seconds after the last command in a test profile."""
        sleep(12)


def new_file(lab):
    folder = lab.folder()
    path = folder / "new.bib"
    shown = lab.done("add", entry("x"), "--bib", path)
    assert "will create" in shown and not path.exists(), shown
    added = lab.done("add", entry("x"), "--bib", path, "--yes")
    assert "Lanterns" in path.read_text(encoding="utf-8")
    plain = folder / "plain.txt"
    plain.write_text("")
    assert path.stat().st_mode == plain.stat().st_mode, f"{path.stat().st_mode:o}"
    assert lab.undo(added)[0] == 0
    # The file goes too where the disk can tell that it is still the one Ibis made.
    assert not path.exists() or not path.read_text(encoding="utf-8").strip()


def fix(lab):
    """The file becomes what the preview showed, also with the same key twice, and Undo gives back every byte."""
    path = lab.folder() / "refs.bib"
    old = ("\ufeff% kept as it is\n" + entry("fen2020") + "\n" + entry("moor", "Bells", 1999) + entry("moor", "Wells")
           + "@comment{mine}\n" + entry("ash2001", "Tides", 2001)).replace("\n", "\r\n").encode()
    for options in [["--sort"], ["--protect-capitals"], ["--key-style", "author-year"]]:
        path.write_bytes(old)
        shown = lab.done("bib", "fix", path, *options)
        assert path.read_bytes() == old, "a preview writes nothing"
        done = lab.done("bib", "fix", path, *options, "--yes")
        now = path.read_bytes()
        assert now != old, f"{options}: {done}"
        for line in re.findall(r"^\+(?!\+\+)(.*)$", shown, re.M):
            assert line.strip().encode() in now, f"{options}: {line} was shown, not written"
        code, said = lab.undo(done)
        assert code == 0 and path.read_bytes() == old, f"{options}: {said}"


def twice(lab):
    path = lab.folder() / "refs.bib"
    path.write_text(entry("moor", "Bells") + "\n" + entry("moor", "Wells"), encoding="utf-8")
    for args in [["cite", "moor"], ["show", "moor"], ["search", "bells"], ["search", "wells"]]:
        said = lab.run(*args, "--file", path)[1]
        assert "(lines 1 and 7)" in said, f"{args}: {said}"


def held(lab):
    """macOS counts a reader as a possible writer. Windows can deny replacement outright."""
    path = lab.folder() / "refs.bib"
    before = entry("fen2020").encode()
    path.write_bytes(before)
    added = lab.done("add", entry("x", "Bells"), "--bib", path, "--yes")
    now = path.read_bytes()
    changes = [["add", entry("y", "Wells"), "--bib", path, "--yes"],
               ["bib", "fix", path, "--protect-capitals", "--yes"]]
    for readable in ([False, True] if WINDOWS else [True]):
        for args in [*changes, None]:
            with holding(path, reads=readable) as handle:
                code, said = lab.run(*args) if args else lab.undo(added)
                if code:
                    assert SYSTEM != "linux" and path_bytes(path, now, readable), said
                    assert not args or "Another program" in said, said
                    continue
                assert not WINDOWS and path.read_bytes() != now, said
                if SYSTEM == "mac":
                    original = late_edit(path, handle, now)
            if args:
                code, said = lab.undo(said)
                assert code == 0 and path.read_bytes() == now, said
            else:
                assert path.read_bytes() == before, said
            if SYSTEM == "mac":
                native_check.until(lambda: any(os.path.samestat(original, f.stat()) and f.read_bytes() == now + LATE
                                               for f in path.parent.glob("refs (other save *).bib")),
                                   "the open file with its late edit to reappear beside the library")
            if not args:
                return
    assert path.read_bytes() == now
    code, said = lab.undo(added)
    assert code == 0 and path.read_bytes() == before, said


LATE = b"\n% late edit\n"


def late_edit(path, handle, now):
    """A slow Mac scan may allow a save only if it leaves the exact original file recoverable."""
    original = os.fstat(handle.fileno())
    assert any(os.path.samestat(original, f.stat()) and f.read_bytes() == now
               for f in path.parent.glob(".ibis-*-waiting-*")), "lost the open file"
    handle.write(LATE)
    handle.flush()
    return original


def path_bytes(path, wanted, readable):
    return not readable or path.read_bytes() == wanted


class holding:
    """A potential writer on Mac, a handle sharing at most reads on Windows."""

    def __init__(self, path, *, reads):
        self.path, self.reads = path, reads

    def __enter__(self):
        if not WINDOWS:
            self.file = self.path.open("ab" if SYSTEM == "mac" else "rb")
            return self.file
        import ctypes
        from ctypes import wintypes
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.kernel.CreateFileW.restype = wintypes.HANDLE
        self.kernel.CloseHandle.argtypes = [wintypes.HANDLE]
        read, opens, share = 0x80000000, 3, 1 if self.reads else 0
        self.file = self.kernel.CreateFileW(str(self.path), read, share, None, opens, 0, None)
        if self.file == wintypes.HANDLE(-1).value:
            raise ctypes.WinError(ctypes.get_last_error())

    def __exit__(self, *_):
        if WINDOWS:
            self.kernel.CloseHandle(self.file)
        else:
            self.file.close()


def older_copy(lab):
    """An editor saves its old text over a change. Undo then has nothing to take back, and leaves the file alone."""
    path = lab.folder() / "refs.bib"
    path.write_text(entry("fen2020"), encoding="utf-8")
    old = path.read_bytes()
    added = lab.done("add", entry("x", "Bells"), "--bib", path, "--yes")
    path.write_bytes(old)
    code, said = lab.undo(added)
    assert "nothing to undo" in said and path.read_bytes() == old, said
    fixed = lab.done("bib", "fix", path, "--protect-capitals", "--yes")
    mine = path.read_text(encoding="utf-8") + "% typed by hand\n"
    path.write_text(mine, encoding="utf-8")
    lab.undo(fixed)
    assert "% typed by hand" in path.read_text(encoding="utf-8")


def together(lab):
    """Several commands change one file at once. What a command says is what the file holds."""
    folder = lab.folder()
    path = folder / "refs.bib"
    path.write_text("".join(entry(f"old{number}", f"Tide {number}") for number in range(40)), encoding="utf-8")
    said = [None] * 7

    def work(at, *args):
        said[at] = lab.run(*args)

    names = [f"Bell{letter}" for letter in "ABCDEF"]
    jobs = [threading.Thread(target=work, args=(at, "add", entry("x", name, 1990 + at), "--bib", path, "--yes"))
            for at, name in enumerate(names)]
    jobs.append(threading.Thread(target=work, args=(6, "bib", "fix", path, "--protect-capitals", "--yes")))
    for job in jobs:
        job.start()
    for job in jobs:
        job.join()
    now = path.read_text(encoding="utf-8")
    for number in range(40):
        assert now.count(f"{{old{number},") == 1, f"old{number} was lost"
    for name, (code, words) in zip(names, said):
        assert (code == 0) == (now.count(f"{name} of") == 1), f"{name}: {code} {words}"
    assert any(code == 0 for code, _ in said)
    assert (said[6][0] == 0) == ("Tide 7 of {DNA}" in now), said[6]


def killed(lab):
    """Killed at any moment of a save, the file is whole: as it was, or as it was to be. The next change works."""
    path = lab.folder() / "refs.bib"
    old = "".join(entry(f"key{9999 - number}", f"Tide {number}") for number in range(2500)).encode()
    path.write_bytes(old)
    then = time()
    lab.done("bib", "fix", path, "--sort", "--yes")
    whole = time() - then
    new = path.read_bytes()
    assert new != old
    ends = set()
    for turn in range(16):
        path.write_bytes(old)
        ran = lab.start("bib", "fix", path, "--sort", "--yes")
        # Mostly near the end, where it writes.
        sleep(whole * (random.random() if turn % 4 == 0 else random.uniform(0.5, 1.05)))
        ran.kill()
        ran.communicate()
        now = path.read_bytes()
        assert now in (old, new), f"{len(now)} bytes after a stop, {len(old)} before"
        ends.add(now == new)
        added = lab.done("add", entry("x", "Bells"), "--bib", path, "--yes")
        code, said = lab.undo(added)
        assert code == 0 and path.read_bytes() in (old, new), said
    left = [name for name in os.listdir(path.parent) if name != path.name]
    assert not left, f"left beside the file: {left}"


def history_off(lab):
    """Without Citation history, no word of a reference stays in Ibis's own folder. Undo works until Ibis ends."""
    lab.done("settings", "set", "recent_citations", "false")
    try:
        path = lab.folder() / "refs.bib"
        path.write_text(entry("fen2020"), encoding="utf-8")
        lab.done("search", "fen", "--file", path)
        for number in range(12):
            # One in three is stopped in the middle.
            ran = lab.start("add", entry("x", f"Zanzibarite {number}"), "--bib", path, "--yes")
            if number % 3 == 0:
                sleep(random.uniform(0.02, 0.3))
                ran.kill()
            ran.communicate()
        before = path.read_bytes()
        for undone in [True, False]:
            lab.done("add", entry("x", "Zanzibarite end"), "--bib", path, "--yes")
            now = path.read_bytes()
            assert now != before
            if undone:
                code, said = lab.undo(lab.run("undo")[1])
                assert code == 0 and path.read_bytes() == before, said
        lab.rest()
        code, said = lab.run("undo")
        assert code and "ibis undo" not in said and path.read_bytes() == now, said
        # Asking for Undo reopened the engine. Windows gives it exclusive access
        # to its lock file, so wait for shutdown before checking every file.
        if WINDOWS:
            lab.rest()
        told = [str(file.relative_to(lab.settings)) for file in lab.settings.rglob("*")
                if file.is_file() and b"Zanzibarite" in file.read_bytes()]
        assert not told, f"the words are in {told}"
    finally:
        lab.done("settings", "set", "recent_citations", "true")


def rights(lab):
    """Who may read and write the file stays as it is. A file nobody may change is refused in words."""
    path = lab.folder() / "refs.bib"
    path.write_text(entry("fen2020"), encoding="utf-8")
    if WINDOWS:
        # Everyone in the group Users, by its number: its name is another one in each language.
        subprocess.run(["icacls", str(path), "/grant", "*S-1-5-32-545:(M)"], check=True, capture_output=True)

        def who():
            return subprocess.run(["icacls", str(path)], check=True, capture_output=True).stdout
    else:
        path.chmod(0o664)

        def who():
            return stat.S_IMODE(path.stat().st_mode)
    before = who()
    lab.done("add", entry("x", "Bells"), "--bib", path, "--yes")
    lab.done("bib", "fix", path, "--protect-capitals", "--yes")
    assert who() == before, f"{before} became {who()}"
    now = path.read_bytes()
    path.chmod(stat.S_IREAD)
    try:
        code, said = lab.run("add", entry("y", "Wells"), "--bib", path, "--yes")
        assert code and path.read_bytes() == now, said
    finally:
        path.chmod(stat.S_IREAD | stat.S_IWRITE)


def undo_alone(lab):
    """`ibis undo` without a name shows the last change. Only a yes takes it back."""
    path = lab.folder() / "refs.bib"
    path.write_text(entry("fen2020"), encoding="utf-8")
    old = path.read_bytes()
    lab.done("add", entry("x", "Bells"), "--bib", path, "--yes")
    now = path.read_bytes()
    code, said = lab.run("undo")
    assert code and "Bells" in said and path.read_bytes() == now, said
    if WINDOWS:
        return
    for typed, left in [("n", now), ("y", old)]:
        said = in_a_terminal([lab.ibis, "undo"], lab.env, typed)
        assert "Bells" in said and path.read_bytes() == left, f"{typed}: {said}"


def in_a_terminal(command, env, typed):
    import pty
    pid, terminal = pty.fork()
    if pid == 0:
        os.execve(command[0], list(map(str, command)), env)
    said = b""
    try:
        while piece := os.read(terminal, 4096):
            said += piece
            if typed and b"[y/N]" in said:
                os.write(terminal, typed.encode() + b"\n")
                typed = None
    except OSError:  # How Linux says that the program has ended.
        pass
    finally:
        os.close(terminal)
        os.waitpid(pid, 0)
    return said.decode("utf-8", "replace")


STEPS = {"new-file": new_file, "fix": fix, "same-key-twice": twice, "held-open": held, "older-copy": older_copy,
         "together": together, "killed": killed, "history-off": history_off, "rights": rights, "undo-alone": undo_alone}


def main(ibis, *only):
    """Every step runs, also after one failed."""
    unknown = set(only) - set(STEPS)
    if unknown:
        sys.exit(f"No such step: {', '.join(unknown)}. There are: {', '.join(STEPS)}")
    if not Path(ibis).is_file():
        sys.exit(f"There is no {ibis}")
    attempt = native_check.Try(SYSTEM, "files", output=native_check.ROOT / ".local" / "try" / f"{SYSTEM}-files.json")
    attempt.begin()
    home = Path(tempfile.mkdtemp(prefix="ibis-files-")).resolve()
    lab = Lab(Path(ibis).resolve(), home)
    error = None
    try:
        for name, step in STEPS.items():
            if not only or name in only:
                with attempt.step(name, alone=True):
                    step(lab)
                print(f"{name}: {attempt.steps[-1]['result']}", flush=True)
    except (Exception, KeyboardInterrupt) as stopped:
        error = stopped
    finally:
        if WINDOWS:
            lab.rest()  # It keeps its folder open.
        shutil.rmtree(home, ignore_errors=True)
    return attempt.end(error)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    sys.exit(main(*sys.argv[1:]))
