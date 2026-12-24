#!/usr/bin/env python3
"""Write a large invented library as one .bib file.

    scripts/dev.sh library COUNT [OUT]

OUT defaults to .local/library/COUNT.bib. A run always writes the same
references, and a smaller library is the start of a larger one. About one
reference in ten comes from fixtures/shared-sources/messy.bib, because every
real library has repeated keys, half-written entries and names in other
scripts. The rest look like a tidy export, half of them with an abstract.
"""
import random
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MESSY = ROOT / "fixtures/shared-sources/messy.bib"

SYLLABLES = "al an ar bel cor da den el fen gar hol in ka lan lo mar mi nor or pel qui ra sel ta ter un vor wen yl zan".split()
GIVEN = "Ada Bram Cleo Dov Eda Fenn Greta Hugo Imri Jun Kaia Lio Mira Neri Orin Pia Quill Rosa Sela Tomas Uma Venn Wren Yara".split()
SUBJECTS = "harbor lantern tide ferry island gazetteer compass beacon estuary foghorn gull kite ledger map orchard quay reef sail signal storm tower wharf bridge clock".split()
QUALITIES = "borrowed brittle calm drifting early folding hidden invented late narrow painted paper quiet restless salted silver slow spiral tidal uneven woven yearly".split()
SHAPES = (
    "{q} {s}s and the {t}", "On the {q} {s}", "A {q} {s} for every {t}", "Measuring {q} {s}s", "How {s}s become {q}: evidence from the {t}",
    "The {q} {s} revisited", "{s}s, {t}s and other {q} things", "Is the {s} {q}? A study of {n} {t}s", "Towards a theory of the {q} {t}",
)
JOURNALS = [f"{kind} of {field}" for kind in ("Journal", "Transactions", "Annals", "Review") for field in (
    "Invented Landscapes", "Paper Navigation", "the Clockwork Shore", "Tidal Studies", "Imaginary Measurement", "Folding Science")]
KINDS = ("article",) * 12 + ("book",) * 2 + ("incollection",) * 2 + ("inproceedings",) * 2 + ("phdthesis", "online")


def words(rng):
    """Invented words, a few of them common and most of them rare, as in any language."""
    made = ["".join(rng.choices(SYLLABLES, k=rng.choice((1, 2, 2, 3, 3, 4)))) for _ in range(6000)]
    return made, [1 / (rank + 3) for rank in range(len(made))]


def tidy(rng, number, vocabulary):
    def pick(options):
        return options[int(rng.random() * len(options))]

    def prose(count):
        return " ".join(rng.choices(vocabulary[0], cum_weights=vocabulary[1], k=count))

    kind = pick(KINDS)
    title = pick(SHAPES).format(q=pick(QUALITIES), s=pick(SUBJECTS), t=pick(SUBJECTS), n=int(rng.random() * 900) + 12)
    title = f"{title[0].upper()}{title[1:]}: {prose(2)}"
    people = [f"{pick(vocabulary[0][500:]).title()}, {pick(GIVEN)}" for _ in range(pick((1, 1, 2, 2, 3, 3, 4, 6)))]
    year = 2026 - int(rng.random() ** 2 * 60)
    page = int(rng.random() * 900) + 1
    fields = {"title": title, "author": " and ".join(people), "year": year}
    if kind == "article":
        fields |= {"journal": pick(JOURNALS), "volume": page // 9 + 1, "number": page % 6 + 1}
    elif kind in ("incollection", "inproceedings"):
        fields["booktitle"] = f"Proceedings on the {pick(QUALITIES)} {pick(SUBJECTS)}"
    elif kind == "phdthesis":
        fields["school"] = "Foldwick Institute of Measurement"
    if kind in ("book", "incollection"):
        fields["publisher"] = "Paper Headland Press"
    if kind in ("article", "incollection", "inproceedings"):
        fields["pages"] = f"{page}--{page + int(rng.random() * 30) + 1}"
    if kind == "online":
        fields["url"] = f"https://example.org/library/{number}"
    elif rng.random() < 0.8:
        fields["doi"] = f"10.0000/library.{number}"
    if rng.random() < 0.5:
        fields["abstract"] = prose(60).capitalize() + "."
    if rng.random() < 0.5:
        fields["keywords"] = f"{pick(SUBJECTS)}, {pick(QUALITIES)}"
    if rng.random() < 0.4:
        fields["file"] = f"Full text:storage/{number:08d}/{number}.pdf:application/pdf"
    key = f"{people[0].split(',')[0].lower()}{year}{pick(SUBJECTS)}{number}"
    body = ",\n".join(f"  {name} = {{{value}}}" for name, value in fields.items())
    return f"@{kind}{{{key},\n{body}\n}}\n"


def library(count):
    """COUNT entries, one string each. An @string line comes with the entry after it."""
    text = MESSY.read_text(encoding="utf-8")
    messy, before = [], ""
    for block in text[text.index("@string"):].rstrip().split("\n\n"):
        if block.startswith("@string"):
            before = block + "\n\n"
        else:
            messy.append(before + block + "\n")
            before = ""
    rng = random.Random(1)
    made, weights = words(rng)
    total, cumulative = 0, []
    for weight in weights:
        total += weight
        cumulative.append(total)
    written = copy = 0
    while written < count:
        copy += 1
        for _ in range(9 * len(messy)):
            if written == count:
                return
            written += 1
            yield tidy(rng, written, (made, cumulative))
        name = f"{rng.choice(QUALITIES)} {rng.choice(SUBJECTS)}"
        for entry in messy[:count - written]:
            written += 1
            yield (entry.replace("messy", f"messy{copy}")
                   .replace("Clockwork", name.capitalize()).replace("clockwork", name))


def main(argv):
    if not argv or len(argv) > 2 or not argv[0].isdecimal() or int(argv[0]) < 1:
        sys.exit("Usage: scripts/dev.sh library COUNT [OUT]")
    count = int(argv[0])
    out = Path(argv[1]) if len(argv) > 1 else ROOT / f".local/library/{count}.bib"
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("w", encoding="utf-8", newline="\n") as file:
        for number, entry in enumerate(library(count)):
            file.write("\n" * (number > 0) + entry)
    print(out)


if __name__ == "__main__":
    main(sys.argv[1:])
