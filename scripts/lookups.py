#!/usr/bin/env python3
"""Ask every lookup service once, through the real program: python3 scripts/lookups.py [IBIS]

The tests answer for these services with invented replies, so they cannot tell
when a service changes. `scripts/dev.sh check real` runs this before a release.

A wrong answer fails. So does "the service couldn't answer" when a plain
request to the same service is answered. A service that is down, or asks to slow down, only warns.
Only public identifiers of well-known works are sent.
"""
import itertools, json, os, subprocess, sys, tempfile, time, urllib.error, urllib.request
from concurrent.futures import ThreadPoolExecutor
from urllib.parse import urlsplit

# What a person types, what its title holds, and an address of the service that answers it.
ASKED = [
    ("10.1038/nature12373", "thermometry in a living cell", "https://api.crossref.org/works/10.1038/nature12373"),
    ("10.5061/dryad.8515", "A new malaria agent", "https://api.datacite.org/dois/10.5061/dryad.8515"),
    ("arXiv:1706.03762", "Attention Is All You Need", "https://export.arxiv.org/api/query?id_list=1706.03762"),
    ("PMID:23903748", "thermometry in a living cell", "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=pubmed&id=23903748"),
    ("PMC4221854", "thermometry in a living cell", "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=pmc&id=4221854"),
    ("ISBN 9780306406157", "Error-correction coding", "https://openlibrary.org/api/books?bibkeys=ISBN:9780306406157&format=json"),
    ("https://openalex.org/W2741809807", "The state of OA", "https://api.openalex.org/works/W2741809807"),
    ("Kucsko, G. (2013). Nanometre-scale thermometry in a living cell. Nature, 500, 54-58.",
     "thermometry in a living cell", "https://api.crossref.org/works/10.1038/nature12373"),
    ("NCT04280705", "Adaptive COVID-19 Treatment Trial", "https://clinicaltrials.gov/api/v2/studies/NCT04280705"),
    ("FR Doc. 2021-10460", "Cybersecurity", "https://www.federalregister.gov/api/v1/documents/2021-10460.json"),
    ("Q42", "Douglas Adams", "https://www.wikidata.org/wiki/Special:EntityData/Q42.json"),
    ("pypi:requests", "requests", "https://pypi.org/pypi/requests/json"),
    ("cran:ggplot2", "Grammar of Graphics", "https://crandb.r-pkg.org/ggplot2"),
    ("npm:react", "react", "https://registry.npmjs.org/react/latest"),
    ("github:psf/requests", "requests", "https://api.github.com/repos/psf/requests"),
    ("https://zenodo.org/records/24692789", "pandas", "https://zenodo.org/api/records/24692789"),
    # The DOI for all versions of a Zenodo record, which its newest one does not answer for.
    ("10.5281/zenodo.3509134", "pandas", "https://zenodo.org/api/records/3509134"),
    ("https://www.gutenberg.org/ebooks/1342", "Pride and Prejudice", "https://www.gutenberg.org/ebooks/1342"),
]
AGENT = "Ibis (https://ibiscite.org)"
# The command line says "source-unavailable" when a lookup takes longer than its ten seconds.
UNANSWERED = {"online-service", "online-offline", "timed-out", "source-unavailable"}


def look_up(ibis, asked):
    with tempfile.TemporaryDirectory(prefix="ibis-lookups-", ignore_cleanup_errors=True) as home:
        open(os.path.join(home, ".ibis-test-profile"), "x").close()
        library = os.path.join(home, "empty.bib")
        open(library, "w").close()
        ran = subprocess.run(
            [ibis, "lookup", "--json", "--file", library, asked], text=True, encoding="utf-8",
            capture_output=True, env=os.environ | {"IBIS_TEST_PROFILE": "0", "IBIS_CONFIG_DIR": home})
    answer = json.loads(ran.stdout)
    if answer["ok"]:
        # A reference with fewer authors than the record is offered as a choice, never taken by itself.
        data = answer["data"]
        record = data.get("record") or data["choices"][0]["record"]
        return record.get("title", ""), None
    return None, answer["error"].get("reason") or answer["error"]["code"]


def answers(address):
    request = urllib.request.Request(address, headers={"User-Agent": AGENT})
    try:
        with urllib.request.urlopen(request, timeout=15):
            return True
    except OSError:
        return False


def outcome(ibis, asked, expected, address):
    title, problem = look_up(ibis, asked)
    for _ in range(3):  # A service that comes and goes is not a fault of Ibis.
        if problem not in UNANSWERED:
            break
        if not answers(address):
            return "not checked: the service is down"
        time.sleep(5)
        title, problem = look_up(ibis, asked)
    if problem == "online-limited":
        return "not checked: the service asks to slow down"
    if problem:
        return f"FAILED: {problem}"
    return "ok" if expected.casefold() in title.casefold() else f"FAILED: got “{title}”"


def new_works(ibis):
    """The filters for DOIs, citing works and dates, with a draft that cites one much cited work."""
    doi, address = "10.1038/nature12373", "https://api.openalex.org/works/W2741809807"
    with tempfile.TemporaryDirectory(prefix="ibis-lookups-", ignore_cleanup_errors=True) as home:
        home = os.path.realpath(home)  # macOS temporary directories can start with the /var symlink.
        open(os.path.join(home, ".ibis-test-profile"), "x").close()
        library, draft = os.path.join(home, "empty.bib"), os.path.join(home, "draft.md")
        open(library, "w").close()
        with open(draft, "w", encoding="utf-8") as file:
            file.write(f"See https://doi.org/{doi}.\n")
        ran = subprocess.run(
            [ibis, "new-works", draft, "--since", "2024-01-01", "--json", "--file", library], text=True,
            encoding="utf-8", capture_output=True, env=os.environ | {"IBIS_TEST_PROFILE": "0", "IBIS_CONFIG_DIR": home})
    answer = json.loads(ran.stdout)
    if not answer["ok"]:
        problem = answer["error"].get("reason") or answer["error"]["code"]
        if problem == "online-limited" or problem in UNANSWERED and not answers(address):
            return "not checked: the service is down or asks to slow down"
        return f"FAILED: {problem}"
    works = answer["data"]["works"]
    right = works and all([shared["doi"] for shared in work["shared"]] == [doi] for work in works)
    return "ok" if right else f"FAILED: got {len(works)} works"


def zotero_org():
    """Before Ibis files references in a zotero.org collection it asks for exactly those, by key, without their PDFs and
    notes. The library is the public one in zotero.org's own examples."""
    library = "https://api.zotero.org/users/475425/items/top?format=keys&"

    def keys(asked):
        request = urllib.request.Request(library + asked, headers={"User-Agent": AGENT, "Zotero-API-Version": "3"})
        with urllib.request.urlopen(request, timeout=15) as answer:
            return sorted(answer.read().decode().split())

    try:
        some = keys("limit=2")
        found = keys(f"itemKey={','.join(some)}&limit=50")
    except urllib.error.HTTPError as error:
        return f"FAILED: {error}" if error.code < 500 and error.code != 429 else "not checked: the service is down"
    except OSError:
        return "not checked: the service is down"
    return "ok" if len(some) == 2 and found == some else f"FAILED: asked for {some}, got {found}"


def main():
    ibis = sys.argv[1] if len(sys.argv) > 1 else "target/debug/ibis"
    services = {}
    for row in ASKED:
        services.setdefault(urlsplit(row[2]).hostname, []).append(row)
    # Every service at once, but one question at a time to each.
    with ThreadPoolExecutor() as at_once:
        web = at_once.submit(zotero_org)
        said = list(at_once.map(lambda rows: [(row[0], outcome(ibis, *row)) for row in rows], services.values()))
        said.append([("openalex.org: new works that share a reference", new_works(ibis))])
        said.append([("zotero.org: two references by key", web.result())])
    for asked, result in itertools.chain(*said):
        print(f"{asked[:60]:60} {result}")
    if failed := sum(result.startswith("FAILED") for _, result in itertools.chain(*said)):
        raise SystemExit(f"{failed} lookups failed.")


if __name__ == "__main__":
    main()
