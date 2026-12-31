#!/usr/bin/env python3
"""Random rounds with an invented .bib: Ibis fixes and undoes, a person adds entries by hand in between.

    python3 scripts/bib_rounds.py target/debug/ibis SEED [ROUNDS]

After each round nothing typed by hand may be missing, a refused Undo may not have changed the file, and when every
change was taken back the first entries stand there again. "wrong 0" is good. A seed repeats the same rounds."""
import random
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import files_try

PEOPLE = ["Vale", "Moor", "Lee", "Reed", "Fen", "Okafor"]
WORDS = ["Tide", "Wall", "Bell", "Salt", "Lamp", "DNA"]
JOURNALS = ["Journal of Tides", "journal of tides", "J. Walls"]
FIXES = {"sort": ["--sort"], "journals": ["--journals"], "capitals": ["--protect-capitals"]}


def entry(pick):
    name, year = pick.choice(PEOPLE), pick.randint(2000, 2005)
    key = f"{name.lower()}{year}{pick.choice('abcdef')}"
    return key, (f"@article{{{key}, author={{{name}, X.}}, title={{The {pick.choice(WORDS)} and {pick.choice(WORDS)}}}, "
                 f"journal={{{pick.choice(JOURNALS)}}}, year={{{year}}}}}")


def entries(text):
    """Every entry with its spaces evened out. In these files an entry begins at the start of a line."""
    return sorted(re.sub(r"\s+", " ", part).strip() for part in re.split(r"^(?=@)", text, flags=re.M) if part.strip())


class Round:
    def __init__(self, lab, pick):
        self.lab, self.pick = lab, pick
        self.folder = lab.folder()
        self.path = self.folder / "refs.bib"
        first = {}
        while len(first) < 4:
            first.setdefault(*entry(pick))
        self.first = "\n".join(first.values()) + "\n"
        self.path.write_text(self.first, encoding="utf-8")
        self.told, self.tokens, self.by_hand, self.wrong = [self.first], [], [], []
        self.undone = self.refused = 0
        self.all_back = True

    def text(self):
        return self.path.read_text(encoding="utf-8")

    def fix(self):
        pick, kind = self.pick, self.pick.choice([*FIXES, "keys", "merge", "replace"])
        if kind == "merge":
            other = self.folder / "other.bib"
            other.write_text("\n".join(entry(pick)[1] for _ in range(2)) + "\n", encoding="utf-8")
            args = ["merge", self.path, other]
        elif kind == "replace":
            args = ["replace", self.path, "--find", pick.choice(WORDS), "--replace", pick.choice(["Moss", "Sea"]),
                    "--field", "title"]
        elif kind == "keys":
            args = ["fix", self.path, "--key-style", pick.choice(["author-year-word", "author-year"])]
        else:
            args = ["fix", self.path, *FIXES[kind]]
        before = self.text()
        _, said = self.lab.run("bib", *args, "--yes")
        self.told.append(f"{kind}: {said}\n{self.text()}")
        token = re.search(r"undo .*?\b([0-9a-f]{20,})", said)
        if token:
            self.tokens.append(token[1])
        elif self.text() != before:
            self.wrong.append("changed, but offers no Undo")

    def type_by_hand(self):
        title = f"By hand {len(self.by_hand) + 1}"
        lines = self.text().split("\n")
        places = [at for at, line in enumerate(lines) if line.startswith("@")] + [len(lines)]
        lines.insert(self.pick.choice(places),
                     f"@book{{hand{len(self.by_hand) + 1}x, author={{Hand, H.}}, title={{{title}}}, year={{1999}}}}")
        self.path.write_text("\n".join(lines), encoding="utf-8")
        self.by_hand.append(title)
        self.told.append(f"typed by hand\n{self.text()}")

    def undo(self, token):
        before = self.text()
        code, said = self.lab.run("bib", "undo", self.path, token)
        self.told.append(f"undo, {code}: {said}\n{self.text()}")
        self.undone += code == 0
        self.refused += code != 0
        # "stays" names an entry that Undo left on purpose.
        self.all_back &= code == 0 and "stay" not in said
        if code and self.text() != before:
            self.wrong.append("Undo refused, yet the file changed")

    def run(self):
        for _ in range(self.pick.randint(3, 7)):
            kind = self.pick.random()
            if kind < 0.5:
                self.fix()
            elif kind < 0.75:
                self.type_by_hand()
            elif self.tokens:
                self.undo(self.tokens.pop(self.pick.randrange(len(self.tokens))))
        while self.tokens:
            self.undo(self.tokens.pop())
        self.wrong += [f"{title} is gone or there twice" for title in self.by_hand if self.text().count(title) != 1]
        left = [one for one in entries(self.text()) if "By hand" not in one]
        if self.all_back and left != entries(self.first):
            self.wrong.append("all was taken back, but the first entries differ")
        return self.wrong


def main():
    ibis, seed, rounds = str(Path(sys.argv[1]).resolve()), int(sys.argv[2]), int((sys.argv + ["20"])[3])
    wrong = undone = refused = 0
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as home:
        lab = files_try.Lab(ibis, Path(home))
        for number in range(rounds):
            one = Round(lab, random.Random(seed * 100_000 + number))
            for problem in one.run():
                wrong += 1
                print(f"round {number}: {problem}\n" + "\n---\n".join(one.told))
            undone, refused = undone + one.undone, refused + one.refused
        lab.rest()
    print(f"{rounds} rounds, {undone} undone, {refused} refused, wrong {wrong}")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
