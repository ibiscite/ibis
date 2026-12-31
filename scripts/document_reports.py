#!/usr/bin/env python3
"""Are the problems Ibis reports in a document true? 50 invented documents, with what is right written down first.

    IBIS_PDFIUM=... python3 scripts/document_reports.py target/debug/ibis WORKFOLDER   (needs pandoc)

A document's list holds (kind of problem, key or part of the quoted text). A finding that isn't in it is a false
alarm, one that is missing was overlooked. Checks cover the selected file and report included chapters as unread."""
import json, os, pathlib, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

ibis, work = str(pathlib.Path(sys.argv[1]).resolve()), pathlib.Path(sys.argv[2])
work.mkdir(parents=True, exist_ok=True)
BIB = r"""
@article{vale2024, author={Vale, Mira and Orr, Tam}, title={Paper Lanterns in Coastal Towns}, journal={Invented Letters}, year={2024}, volume={3}, pages={10--28}}
@book{orr:2019, author={Orr, Tam}, title={A History of Small Harbours}, publisher={Quay Press}, year={2019}}
@incollection{lind-2020a, author={Lind, Jo}, title={Tides and Trade}, booktitle={Harbours}, publisher={Quay Press}, year={2020}, pages={101--130}}
@incollection{lind-2020b, author={Lind, Jo}, title={Wind and Trade}, booktitle={Harbours}, publisher={Quay Press}, year={2020}, pages={131--150}}
@inproceedings{Müller_2021, author={Müller, Käthe}, title={Lamps at Sea}, booktitle={Proc. Invented Conf.}, year={2021}, pages={1--8}}
@misc{who2022, author={{Invented Health Office}}, title={Report on Lamps}, year={2022}, url={https://example.org/lamps}}
@phdthesis{tran2018thesis, author={Tran, An}, title={On Quiet Signals}, school={Invented University}, year={2018}}
@article{DBLP:journals/inv/Koh23, author={Koh, Bo}, title={Graphs of Lanterns}, journal={Inv. Computing}, year={2023}, pages={e14}}
@online{o'neil2023, author={O'Neil, Sam}, title={Lantern Blog}, year={2023}, url={https://example.org/blog}}
@legislation{lampact, title={Lamp Act}, year={1906}}
@article{twice, author={Ash, Lee}, title={First Twice}, journal={Inv. J.}, year={2001}}
@article{twice, author={Elm, Kit}, title={Second Twice}, journal={Inv. J.}, year={2002}}
@article{quoted2020, author={Reed, Ola}, title={The Quiet Harbour}, journal={Inv. J.}, year={2020}, pages={1--3}, file={:quoted.pdf:PDF}}
"""
PAGES = [
    "The harbour kept its lanterns lit through the longest winter anyone remembered. Boats came home by their light.",
    "Fishers trusted the lamps more than the charts, because the charts were drawn by strangers. Nobody argued about it.",
    "When the last lantern was sold, the town agreed to remember it in the name of the square.",
]
D = {}
def doc(name, text, right=(), extra=None, make=None):
    assert name not in D
    D[name] = (text, list(right), extra or {}, make)
Y = "---\ntitle: Invented\nbibliography: refs.bib\n---\n\n"
M = "missing"
# --- Markdown, Quarto, R Markdown (18)
doc("01-plain.md", Y+"Lanterns guided boats [@vale2024, p. 12]. @orr:2019 agrees.\n")
doc("02-mail.md", Y+"Write to mira@example.org or see <https://example.org/@mira/post>. Lanterns [@vale2024].\n")
doc("03-code.md", Y+"Use a decorator:\n\n```python\n@cached\ndef f(): return '@nobody2020'\n```\n\nand `@inline_thing` too [@who2022].\n")
doc("04-crossref.qmd", Y+"See @fig-lamps, @tbl-count, @sec-method and @eq-light [@vale2024].\n\n![Lamps](lamps.png){#fig-lamps}\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n: Count {#tbl-count}\n\n## Method {#sec-method}\n\n$$ x = 1 $$ {#eq-light}\n")
doc("05-many.md", Y+"[see @vale2024, pp. 12-14; also @lind-2020a, chap. 2; -@orr:2019] and [-@tran2018thesis].\n")
doc("06-typo.md", Y+"Lanterns [@vale2042] were cheap [@orr:2019].\n", [(M,"vale2042")])
doc("07-comment.md", Y+"Text [@vale2024].\n\n<!-- find a source: [@todo2020] -->\n\nMore text.\n")
doc("08-narrative.md", Y+"@vale2024 [p. 12] says so. As @Müller_2021 showed, lamps drift. So says @orr:2019.\n")
doc("09-notes.md", Y+"A claim.[^1] Another.^[Inline, see @lind-2020b, p. 140.]\n\n[^1]: Compare [@lind-2020a, pp. 101--103] and [@ghost1999].\n", [(M,"ghost1999")])
doc("10-roman.md", Y+"Preface [@orr:2019, p. iv; @vale2024, pp. 10, 12 and 14 f.].\n")
doc("11-braces.md", Y+"Graphs [@DBLP:journals/inv/Koh23, p. e14] and [@{DBLP:journals/inv/Koh23}, {p. e14, sec. 2}].\n")
doc("12-escaped.md", Y+"The handle \\@lampclub posted. An address: lamp\\@example.org. [@who2022]\n")
doc("13-twice.md", Y+"Ash wrote [@twice].\n", [("duplicate|ambiguous","twice")])
doc("14-roxygen.Rmd", Y+"```{r}\n#' @param x a lamp\n#' @return light\nf <- function(x) x@slot\n```\n\nText [@tran2018thesis, 44].\n")
doc("15-unclosed.md", Y+"Lanterns were bright [@vale2024, p. 12 and nobody closed it.\n\nNext paragraph [@orr:2019].\n", [("unclosed","")])
doc("16-inline-refs.md", "---\nbibliography: refs.bib\nreferences:\n- id: own2020\n  type: book\n  title: Written Here\n  issued: 2020\nnocite: |\n  @who2022, @lampact\n---\n\nSee [@own2020; @vale2024].\n")
doc("17-math-table.md", Y+"Let $a@b$ and $$ x_{@} = 1 $$. \n\n| Source | Lamps |\n|---|---|\n| @vale2024 | 12 |\n| [@orr:2019, p. 3] | 14 |\n")
doc("18-three-wrong.md", Y+"[@vale2024; @nobody2001; @orr2019] and @missing-one.\n", [(M,"nobody2001"),(M,"orr2019"),(M,"missing-one")])
# --- LaTeX (15)
def tex(body, pre=r"\usepackage{natbib}", end=r"\bibliography{refs}"):
    return "\\documentclass{article}\n"+pre+"\n\\begin{document}\n"+body+"\n"+end+"\n\\end{document}\n"
BL = r"\usepackage{biblatex}\addbibresource{refs.bib}"
doc("19-natbib.tex", tex(r"Lanterns \citep[see][p.~12]{vale2024}. \citet{orr:2019} and \citeauthor*{lind-2020a} agree \cite{ who2022 , tran2018thesis }."))
doc("20-biblatex.tex", tex(r"\textcite[12]{vale2024} and \parencites[1]{Müller_2021}[4]{orr:2019}. \autocite*{who2022}\footcite[cf.][]{lind-2020b}. \fullcite{tran2018thesis}", BL, r"\printbibliography"))
doc("21-comment.tex", tex("Text \\cite{vale2024}. % \\cite{todo2020}\n100\\% sure \\cite{orr:2019}."))
doc("22-verbatim.tex", tex("\\verb|\\cite{nokey}| and\n\\begin{verbatim}\n\\cite{nokey2}\n\\end{verbatim}\n\\begin{lstlisting}\n@decor \\cite{nokey3}\n\\end{lstlisting}\n\\cite{vale2024}", r"\usepackage{listings}"))
doc("23-macro.tex", tex(r"\seealso{vale2024} \cite{orr:2019}", "\\newcommand{\\seealso}[1]{(see also \\cite{#1})}"))
doc("24-input.tex", tex("\\input{chapter}\n\\cite{vale2024}"), extra={"chapter.tex": r"A chapter \cite{lind-2020a}."})
doc("25-input-wrong.tex", tex("\\input{chapter2}\n\\cite{vale2024}"), extra={"chapter2.tex": r"A chapter \cite{lost2011}."})
doc("26-nocite.tex", tex(r"\nocite{who2022,lampact} Text \cite{vale2024}."))
doc("27-bibitem.tex", tex(r"Text \cite{handmade}.", "", "\\begin{thebibliography}{9}\n\\bibitem{handmade} A. Hand, \\emph{Made}, 2000.\n\\end{thebibliography}"))
doc("28-iffalse.tex", tex("\\iffalse\nOld \\cite{gone2001}\n\\fi\nText \\cite{vale2024}."))
doc("29-newline.tex", tex("Text \\citep[see][for lamps]{vale2024,%\n  orr:2019,\n  lind-2020b}."))
doc("30-wrong.tex", tex(r"Text \cite{vale2024,valle2024} and \citet{Orr:2019x}."), [(M,"valle2024"),(M,"Orr:2019x")])
doc("31-refs.tex", tex(r"\label{sec:lamps} See \ref{sec:lamps}, \cref{fig:x}, \href{mailto:mira@example.org}{mail}, \citeyear{vale2024}, \citealt{o'neil2023}."))
doc("32-beamer.tex", "\\documentclass{beamer}\n"+BL+"\n\\begin{document}\n\\begin{frame}{Lamps}\n\\footfullcite{vale2024}\n\\only<2>{\\cite<2>{orr:2019}}\n\\end{frame}\n\\end{document}\n")
doc("33-twice.tex", tex(r"\cite{twice}"), [("duplicate|ambiguous","twice")])
EXPECTED_UNREAD = {"24-input.tex": ["chapter"], "25-input-wrong.tex": ["chapter2"]}
# --- Typst (7)
def typ(body): return body+'\n\n#bibliography("refs.bib")\n'
doc("34-plain.typ", typ("Lanterns @vale2024[p. 12] and #cite(<orr:2019>, form: \"prose\")."))
doc("35-labels.typ", typ("= Lamps <lamps>\nSee @lamps and @fig-one.\n#figure([x], caption: [One]) <fig-one>\nText @who2022."))
doc("36-mail.typ", typ("Write to mira\\@example.org or #link(\"mailto:mira@example.org\"). @vale2024"))
doc("37-raw.typ", typ("```py\n@cached\n```\n`@raw` // @todo2020\n/* @gone2001 */ @tran2018thesis"))
doc("38-wrong.typ", typ("Text @vale2024 and @nothere2020."), [(M,"nothere2020")])
doc("39-label-key.typ", typ("#cite(label(\"DBLP:journals/inv/Koh23\")) and @lind-2020a."))
doc("40-equation.typ", typ("$ x = 1 $ <eq:light>\nBy @eq:light, @Müller_2021 is right."))
# --- Word and OpenDocument, written by pandoc and by python-docx (6)
def office(path, text):
    subprocess.run(["pandoc","-f","markdown-citations","-o",path],input=text,text=True,check=True)
doc("41-markers.docx", "Lanterns [@vale2024, p. 12] and mira@example.org.\n\n| a | b |\n|---|---|\n| [@orr:2019] | 2 |\n", make=office)
doc("42-wrong.docx", "Lanterns [@vale2024] and **bold** [@no**body**2002].\n", [(M,"nobody2002")], make=office)
doc("43-notes.odt", "A claim.[^1]\n\n[^1]: Compare [@lind-2020a, p. 102].\n", make=office)
doc("44-wrong.odt", "Text [@vale2024; @absent2003].\n", [(M,"absent2003")], make=office)
doc("45-brackets.docx", "Figures [1, 2], an aside [sic], an interval [0, 1] and an array x[3] do not cite. [@who2022]\n", make=office)
doc("46-plain.docx", "Only typed text (Vale & Orr, 2024) and no marker at all.\n", make=office)
# --- Code comments and quotations (4)
doc("47-model.py", '"""Lamps."""\nimport functools\n\n@functools.cache  # decay as in [@vale2024, p. 12]\ndef f(x):\n    s = "[@string2020]"\n    return x  # see [@lind-2020a, pp. 500-501]\n', [("page-out-of-range","lind-2020a")])
doc("48-lib.rs", "// From [@orr:2019, p. 7].\n/* and [@vale2024, pp. 10-11] */\nfn main() { let s = \"[@string2020]\"; }\n")
doc("49-quotes.md", Y+'“Boats came home by their light” [@quoted2020, p. 1]. “Fishers trusted the lamps more than the charts, because the charts were drawn by strangers” [@quoted2020, p. 2]. She says that "the town agreed to\nremember it" [@quoted2020, p. 3].\n')
doc("50-misquoted.md", Y+'“Boats came home by their light” [@quoted2020, p. 3]. “The harbour sold every single boat it had before spring” [@quoted2020, p. 2].\n', [("quote-on-other-page","quoted2020"),("quote-not-found|quote-similar","quoted2020")])
assert len(D) == 50

def pdf():
    """One page per text, with printed page numbers 1 to 3."""
    objects = ["<</Type/Catalog/Pages 2 0 R/PageLabels<</Nums[0<</S/D/St 1>>]>>>>",
               "<</Type/Pages/Count 3/Kids[4 0 R 6 0 R 8 0 R]>>",
               "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    for i, page in enumerate(PAGES):
        words, rows = page.split(), []
        while words: rows.append(" ".join(words[:9])); words = words[9:]
        body = "BT /F1 12 Tf 60 700 Td 16 TL " + " ".join(f"({row}) Tj T*" for row in rows) + " ET"
        objects += [f"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 3 0 R>>>>/Contents {5+2*i} 0 R>>",
                    f"<</Length {len(body)}>>stream\n{body}\nendstream"]
    out, places = "%PDF-1.7\n", []
    for n, o in enumerate(objects, 1):
        places.append(len(out)); out += f"{n} 0 obj\n{o}\nendobj\n"
    table = "".join(f"{p:010} 00000 n \n" for p in places)
    return out + f"xref\n0 {len(objects)+1}\n0000000000 65535 f \n{table}trailer<</Size {len(objects)+1}/Root 1 0 R>>\nstartxref\n{len(out)}\n%%EOF\n"

profile = work/"profile"; profile.mkdir(exist_ok=True); (profile/".ibis-test-profile").touch()
docs = work/"docs"; docs.mkdir(exist_ok=True)
(docs/"refs.bib").write_text(BIB)
(docs/"quoted.pdf").write_text(pdf())
env = {**os.environ, "IBIS_CONFIG_DIR": str(profile)}
def run(name):
    text, right, extra, make = D[name]
    path = docs/name
    for file, body in extra.items(): (docs/file).write_text(body)
    make(path, text) if make else path.write_text(text)
    # Word files, code and a list typed in the text name no bibliography, so one is given.
    own = [] if "bibitem" not in name and path.suffix in (".md",".qmd",".Rmd",".tex",".typ") else ["--file", docs/"refs.bib"]
    out = subprocess.run([ibis,"check",path,"--quotes","--json",*own],env=env,capture_output=True,text=True)
    return name, right, out
false, missed, failed, coverage = [], [], [], []
with ThreadPoolExecutor(4) as pool:
    for name, right, out in pool.map(run, sorted(D)):
        try: answer = json.loads(out.stdout)
        except ValueError: failed.append((name, out.stderr[-300:])); continue
        if "data" not in answer: failed.append((name, out.stdout[:300])); continue
        data = answer["data"]
        unread = data.get("unread_files", [])
        expected_unread = EXPECTED_UNREAD.get(name, [])
        if unread != expected_unread:
            coverage.append((name, "expected unread", expected_unread, "reported", unread))
        found = data.get("findings", data.get("problems"))
        left = list(right)
        for f in found:
            kind, words = f.get("problem"), json.dumps(f, ensure_ascii=False)
            hit = next((r for r in left if kind in r[0].split("|") and r[1] in words), None)
            if hit: left.remove(hit)
            else: false.append((name, words))
        missed += [(name, r) for r in left]
        note = "OVERLOOKED" if left else "INCLUDE NOT READ" if expected_unread else ""
        print(name, len(found), "found,", len(right), "expected", note)
print("\nFALSE ALARMS", len(false)); [print(*x) for x in false]
print("OVERLOOKED", len(missed)); [print(*x) for x in missed]
print("NOT READ", len(failed)); [print(*x) for x in failed]
print("UNREAD FILES MISMATCH", len(coverage)); [print(*x) for x in coverage]
sys.exit(bool(false or failed or missed or coverage))
