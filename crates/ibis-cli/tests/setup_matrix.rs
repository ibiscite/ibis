//! The setup matrix: the library setups researchers have (no library, BibTeX,
//! biblatex, BibDesk, CSL-JSON, RIS, CSV, EndNote XML, Zotero open with and
//! without Better BibTeX, several libraries at once), each read and cited
//! through the command line, MCP and the shared engine, cold and warm.
//!
//! The table goes to `target/matrix/setup.md`; see `matrix/mod.rs`. Every record is invented.
#![cfg(test)]

mod matrix;

use ibis::mcp;
use ibis_engine::test_support::TestHome;
use ibis_engine::{Cancellation, Engine};
use matrix::zotero::{Zotero, hold_closed, zotero_item};
use matrix::{Known, Matrix, Outcome};
use serde_json::{Value, json};
use std::io::Cursor;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const IBIS: &str = env!("CARGO_BIN_EXE_ibis");

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// Failures reported elsewhere, each as it shows today.
const KNOWN: &[Known] = &[
    Known {
        setup: SAME_DOI,
        front: "cli",
        case: "apa: the shared key",
        seen: "several references use the citation key",
        report: SHARED,
    },
    Known {
        setup: SAME_DOI,
        front: "cli",
        case: "pandoc: the shared key",
        seen: "several references use the citation key",
        report: SHARED,
    },
    Known {
        setup: SAME_DOI,
        front: "mcp",
        case: "apa: the shared key",
        seen: "Several references use this citation key",
        report: SHARED,
    },
    Known {
        setup: ZOTERO_AND_EXPORT,
        front: "cli",
        case: "pandoc: the key both hold",
        seen: "several references use the citation key",
        report: SHARED,
    },
    Known {
        setup: ZOTERO_AND_EXPORT,
        front: "cli",
        case: "apa: the key both hold",
        seen: "several references use the citation key",
        report: SHARED,
    },
    Known {
        setup: "BibTeX (.bib)",
        front: "cli",
        case: "howpublished text is kept",
        seen: "could not be fully converted",
        report: "plain howpublished text is dropped with a warning that it 'is private'; reported to Core",
    },
];
const SHARED: &str = "a key two libraries hold for one DOI refuses, though its search row cites; reported to Core";
const SAME_DOI: &str = "BibTeX + CSL-JSON, same DOI";
const ZOTERO_AND_EXPORT: &str = "Zotero + its Better BibTeX .bib";

/// One command line, in process, over `engine`: exit code, stdout, stderr.
fn cli(engine: &Engine, args: &[&str]) -> (u8, String, String) {
    let mut arguments = vec!["ibis".into()];
    arguments.extend(args.iter().map(Into::into));
    let (mut output, mut errors) = (Vec::new(), Vec::new());
    let code = ibis::run_with(
        engine.clone(),
        arguments,
        Cursor::new(Vec::new()),
        &mut output,
        &mut errors,
        ibis::OutputMode::Plain,
    );
    (
        code,
        String::from_utf8(output).unwrap(),
        String::from_utf8(errors).unwrap(),
    )
}

fn shown(code: u8, out: &str, err: &str) -> String {
    let err: Vec<&str> = err
        .lines()
        .filter(|line| !line.contains("library has warnings"))
        .collect();
    format!(
        "{}{} [exit {code}]",
        out.trim_end(),
        if err.is_empty() {
            String::new()
        } else {
            format!(" ⟨{}⟩", err.join(" / "))
        }
    )
}

fn equal(seen: &str, expected: &str) -> Result<(), String> {
    if seen == expected {
        Ok(())
    } else {
        Err(format!("expected `{expected}`"))
    }
}

fn ends(seen: &str, expected: &str) -> Result<(), String> {
    if seen.ends_with(expected) {
        Ok(())
    } else {
        Err(format!("expected it to end `{expected}`"))
    }
}

/// One MCP tool call, as a 2026-07-28 client sends it.
fn mcp_tool(engine: &Engine, name: &str, arguments: Value) -> Value {
    let message = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
    "name":name,"arguments":arguments,
    "_meta":{
        "io.modelcontextprotocol/protocolVersion": mcp::PROTOCOL_VERSION,
        "io.modelcontextprotocol/clientInfo": {"name": "matrix", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {}
    }}});
    mcp::handle(engine, &mut mcp::Session::default(), &message).unwrap()["result"].clone()
}

fn engine_with(files: &[&Path]) -> Engine {
    let engine = Engine::new().unwrap().without_file_watches();
    for file in files {
        engine.open_file_id(file, &Cancellation::default()).unwrap();
    }
    engine
}

/// The common styles and key syntaxes, each with the one citation it writes
/// for `vale2024` with a page, "see" before and "for maps" after.
const STYLED: &[(&str, &str)] = &[
    ("apa", "(see Vale & Øster, 2024, p. 12 for maps)"),
    ("chicago-author-date", "(see Vale and Øster 2024, 12 for maps)"),
    (
        "chicago-notes-bibliography",
        "see Ada Vale and Åse Øster, “Lanterns at the Edge of Maps,” Journal of Invented Studies 12 (2024): 12, https://doi.org/10.0000/invented.lantern for maps.",
    ),
    (
        "ieee",
        "A. Vale and Å. Øster, “Lanterns at the Edge of Maps,” Journal of Invented Studies, vol. 12, pp. 101–118, 2024, doi: 10.0000/invented.lantern.",
    ),
    (
        "vancouver-nlm",
        "Vale A, Øster Å. Lanterns at the Edge of Maps. Journal of Invented Studies. 2024;12:101–18. doi:10.0000/invented.lantern",
    ),
    ("harvard-cite-them-right", "(see Vale and Øster, 2024, p. 12 for maps)"),
    ("pandoc", "[see @vale2024, {p. 12}, for maps]"),
    ("cite", "see \\cite[p.~12, for maps]{vale2024}"),
    ("typst", "see @vale2024[p. 12, for maps]"),
];

/// Text and BibTeX libraries, one by one: what `libraries` reports and the
/// citations each writes, through the command line in plain text and JSON.
fn file_libraries(matrix: &mut Matrix) {
    let bibtex = fixture("matrix/bibtex.bib");
    let engine = engine_with(&[&bibtex]);
    let setup = "BibTeX (.bib)";
    let (code, out, err) = cli(&engine, &["libraries", "--file", bibtex.to_str().unwrap()]);
    matrix.check(
        setup,
        "cli",
        "libraries",
        &shown(code, &out, &err),
        ends(&shown(code, &out, &err), "bibtex.bib\t7 items [exit 0]"),
    );
    for (style, expected) in STYLED {
        let (code, out, err) = cli(
            &engine,
            &[
                "cite",
                "vale2024",
                "--locator",
                "p. 12",
                "--prefix",
                "see",
                "--suffix",
                "for maps",
                "--format",
                style,
            ],
        );
        let seen = shown(code, &out, &err);
        matrix.check(
            setup,
            "cli",
            &format!("{style}: page, before and after"),
            &seen,
            equal(out.trim_end(), expected),
        );
    }
    for (case, args, expected) in [
        (
            "apa: LaTeX-escaped names",
            &["muller2019"][..],
            "(Müller & Nuñez, 2019)",
        ),
        ("apa: crossref chapter", &["kim2018"][..], "(Kim, 2018)"),
        ("apa: no author", &["almanac2020"][..], "(An Anonymous Almanac, 2020)"),
        ("apa: no year", &["roe-undated"][..], "(Roe, n.d.)"),
        ("apa: no title", &["fen2021"][..], "(Fen, 2021)"),
        (
            "apa: three references",
            &["vale2024", "kim2018", "--locator", "ch. 3", "roe-undated"][..],
            "(Kim, 2018, Chapter 3; Roe, n.d.; Vale & Øster, 2024)",
        ),
        (
            "chicago-notes-bibliography: crossref chapter",
            &["kim2018", "--format", "chicago-notes-bibliography"][..],
            "Sol Kim, “A Chapter on Tides,” in The Collected Tides, ed. Pia Lund (Invented House, 2018).",
        ),
    ] {
        let mut full = vec!["cite"];
        full.extend_from_slice(args);
        if !args.contains(&"--format") {
            full.extend(["--format", "apa"]);
        }
        let (code, out, err) = cli(&engine, &full);
        matrix.check(
            setup,
            "cli",
            case,
            &shown(code, &out, &err),
            equal(out.trim_end(), expected),
        );
    }
    let (code, out, err) = cli(&engine, &["cite", "vale2024", "--format", "apa", "--json"]);
    let text = serde_json::from_str::<Value>(&out)
        .ok()
        .and_then(|reply| reply["data"]["text"].as_str().map(str::to_owned));
    matrix.check(
        setup,
        "cli --json",
        "apa",
        &shown(code, &out, &err),
        equal(text.as_deref().unwrap_or(""), "(Vale & Øster, 2024)"),
    );
    let reply = mcp_tool(
        &engine,
        "cite",
        json!({"items":[{"ref":"vale2024","locator":"p. 12","prefix":"see","suffix":"for maps"}],"style":"apa"}),
    );
    let text = reply["structuredContent"]["text"].as_str().unwrap_or_default();
    matrix.check(
        setup,
        "mcp",
        "apa: page, before and after",
        &reply.to_string(),
        equal(text, STYLED[0].1),
    );

    let folder = tempfile::tempdir().unwrap();
    let misc = folder.path().join("misc.bib");
    std::fs::write(
        &misc,
        "@misc{fen2021,author={Fen, Mira},title={Field Notes},year={2021},howpublished={Invented archive}}\n",
    )
    .unwrap();
    let (code, out, err) = cli(
        &engine_with(&[&misc]),
        &["cite", "fen2021", "--format", "chicago-notes-bibliography"],
    );
    matrix.check(
        setup,
        "cli",
        "howpublished text is kept",
        &shown(code, &out, &err),
        if out.contains("Invented archive") {
            Ok(())
        } else {
            Err("the publication note is dropped".into())
        },
    );

    let biblatex = fixture("matrix/biblatex.bib");
    let engine = engine_with(&[&biblatex]);
    let setup = "biblatex (.bib)";
    for (case, key, expected) in [
        (
            "apa bibliography: xdata publisher",
            "oro2015",
            "Oro, T. (2015). A Book of Bridges. Invented University Press.",
        ),
        (
            "apa bibliography: corporate author, journaltitle",
            "consortium2023",
            "Invented Tide Consortium. (2023). Tide Tables for Imaginary Coasts. Annals of Made-up Oceans, 7(2), 45–67.",
        ),
        (
            "apa bibliography: online with urldate",
            "site2025",
            "Nakamura, Y. (2025). Notes on an Invented Shoreline. https://example.org/shoreline",
        ),
    ] {
        let (code, out, err) = cli(&engine, &["cite", key, "--format", "apa", "--bibliography"]);
        matrix.check(
            setup,
            "cli",
            case,
            &shown(code, &out, &err),
            equal(out.trim_end(), expected),
        );
    }

    let bibdesk = fixture("matrix/bibdesk.bib");
    let engine = engine_with(&[&bibdesk]);
    let setup = "BibDesk (.bib)";
    let (code, out, err) = cli(&engine, &["libraries", "--file", bibdesk.to_str().unwrap()]);
    matrix.check(
        setup,
        "cli",
        "libraries: groups and alias fields read quietly",
        &shown(code, &out, &err),
        ends(&shown(code, &out, &err), "bibdesk.bib\t2 items [exit 0]"),
    );
    let (code, out, err) = cli(&engine, &["cite", "Lund:2018aa", "Oro:2015ab", "--format", "apa"]);
    matrix.check(
        setup,
        "cli",
        "apa: colon keys, two references",
        &shown(code, &out, &err),
        equal(out.trim_end(), "(Lund & Kim, 2018; Oro, 2015)"),
    );
    let (code, out, err) = cli(&engine, &["cite", "Lund:2018aa", "--format", "pandoc"]);
    matrix.check(
        setup,
        "cli",
        "pandoc: colon key",
        &shown(code, &out, &err),
        equal(out.trim_end(), "[@Lund:2018aa]"),
    );
    let (code, out, err) = cli(&engine, &["outline", "Lund:2018aa"]);
    matrix.push(
        setup,
        "cli",
        "Bdsk-File-1 attachment",
        &shown(code, &out, &err),
        Outcome::Unsupported("BibDesk alias attachments are not read (docs/compatibility.md lists none)"),
    );
    let (code, out, err) = cli(&engine, &["cite", "Lund:2018aa", "--format", "csl-json"]);
    let has_url = serde_json::from_str::<Value>(&out).is_ok_and(|records| records[0]["URL"].is_string());
    matrix.push(
        setup,
        "cli",
        "Bdsk-Url-1 as the URL",
        &shown(code, &out, &err),
        if has_url {
            Outcome::Pass
        } else {
            Outcome::Unsupported("BibDesk's Bdsk-Url-N fields are not read as the URL")
        },
    );

    for (setup, file, query) in [
        ("CSL-JSON", "matrix/same-doi.json", "keyless"),
        ("RIS", "ris/library.ris", "northern lake"),
        ("CSV", "csv/library.csv", "northern lake"),
    ] {
        let engine = engine_with(&[&fixture(file)]);
        let (code, out, err) = cli(&engine, &["search", query, "--json"]);
        let reply: Value = serde_json::from_str(&out).unwrap_or_default();
        let reference = reply["data"]["hits"][0]["row"]["reference"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if reference.is_empty() {
            matrix.check(
                setup,
                "cli",
                "search, then cite the row",
                &shown(code, &out, &err),
                Err("no search row".into()),
            );
            continue;
        }
        let (code, out, err) = cli(&engine, &["cite", &reference, "--format", "apa"]);
        let expected = if setup == "CSL-JSON" {
            "(Nil, 2011)"
        } else {
            "(Doe & Roe, 2026)"
        };
        matrix.check(
            setup,
            "cli",
            "apa: cite a keyless search row",
            &shown(code, &out, &err),
            equal(out.trim_end(), expected),
        );
        let found = mcp_tool(&engine, "search", json!({"query":query}));
        let reply = mcp_tool(
            &engine,
            "cite",
            json!({"items":[{"ref":found["structuredContent"]["hits"][0]["ref"]}],"style":"apa"}),
        );
        matrix.check(
            setup,
            "mcp",
            "apa: search, then cite",
            &reply.to_string(),
            equal(
                reply["structuredContent"]["text"].as_str().unwrap_or_default(),
                expected,
            ),
        );
        let (code, out, err) = cli(&engine, &["cite", &reference, "--format", "pandoc"]);
        matrix.check(
            setup,
            "cli",
            "pandoc: a keyless record refuses",
            &shown(code, &out, &err),
            if code != 0 && out.is_empty() && !err.is_empty() {
                Ok(())
            } else {
                Err("expected a refusal with a reason".into())
            },
        );
    }

    let damaged = fixture("bibtex/damaged.bib");
    let engine = engine_with(&[&damaged]);
    let setup = "damaged .bib";
    let (code, out, err) = cli(&engine, &["cite", "good2", "--format", "apa"]);
    matrix.check(
        setup,
        "cli",
        "apa: a sound entry beside damaged ones",
        &shown(code, &out, &err),
        equal(out.trim_end(), "(Third, 2024)"),
    );
    let (code, out, err) = cli(&engine, &["cite", "good1", "--format", "apa"]);
    matrix.check(
        setup,
        "cli",
        "a duplicate key names both lines",
        &shown(code, &out, &err),
        if code == 4 && err.contains("more than one entry") {
            Ok(())
        } else {
            Err("expected exit 4 naming the duplicate".into())
        },
    );
}

/// What each writing app takes, from the same library.
fn writing_apps(matrix: &mut Matrix) {
    let bibtex = fixture("matrix/bibtex.bib");
    let engine = engine_with(&[&bibtex]);
    let setup = "writing apps";
    for (case, args, expected) in [
        ("Typst: @key", &["vale2024", "--format", "typst"][..], "@vale2024"),
        (
            "Typst: @key[p. 4]",
            &["vale2024", "--locator", "p. 4", "--format", "typst"][..],
            "@vale2024[p. 4]",
        ),
        (
            "Pandoc (Zettlr, Typora, Quarto): [@key, p. 4]",
            &["vale2024", "--locator", "p. 4", "--format", "pandoc"][..],
            "[@vale2024, p. 4]",
        ),
        // Keys only, typed inside an existing \cite{vale2024,|}.
        (
            "LaTeX: a second key inside \\cite{a,|}",
            &["kim2018", "--format", "keys"][..],
            "kim2018",
        ),
        (
            "Slack or email: one plain line",
            &["vale2024", "--format", "apa", "--bibliography"][..],
            "Vale, A., & Øster, Å. (2024). Lanterns at the Edge of Maps. Journal of Invented Studies, 12, 101–118. https://doi.org/10.0000/invented.lantern",
        ),
    ] {
        let mut full = vec!["cite"];
        full.extend_from_slice(args);
        let (code, out, err) = cli(&engine, &full);
        matrix.check(
            setup,
            "cli",
            case,
            &shown(code, &out, &err),
            equal(out.trim_end(), expected),
        );
    }
    let (code, out, err) = cli(&engine, &["cite", "vale2024", "--locator", "p. 4", "--format", "myst"]);
    matrix.push(
        setup,
        "cli",
        "MyST: {cite} with a page",
        &shown(code, &out, &err),
        if out.contains("p. 4") {
            Outcome::Pass
        } else {
            Outcome::Missing("the page is left out; sphinxcontrib-bibtex 2.6 reads {cite:p}`{see}key{p. 4}`")
        },
    );
    let (code, out, err) = cli(&engine, &["outputs"]);
    matrix.push(
        setup,
        "cli",
        "iA Writer or Bear: a [^n] footnote",
        &shown(code, &out, &err).lines().take(1).collect::<String>(),
        Outcome::Missing("no output writes a Markdown footnote and its reference text"),
    );
}

/// Several libraries at once, with one paper in two of them.
fn several_libraries(matrix: &mut Matrix) {
    let setup = SAME_DOI;
    let engine = engine_with(&[&fixture("matrix/bibtex.bib"), &fixture("matrix/same-doi.json")]);
    let (code, out, err) = cli(&engine, &["search", "lanterns edge", "--json"]);
    let reply: Value = serde_json::from_str(&out).unwrap_or_default();
    let hits = reply["data"]["hits"].as_array().cloned().unwrap_or_default();
    matrix.check(
        setup,
        "cli --json",
        "search: one row for the DOI",
        &shown(code, &out, &err).chars().take(200).collect::<String>(),
        if hits.len() == 1 && hits[0]["row"]["candidates"].as_array().map_or(0, Vec::len) == 2 {
            Ok(())
        } else {
            Err(format!("{} rows", hits.len()))
        },
    );
    let row = hits
        .first()
        .and_then(|hit| hit["row"]["reference"].as_str())
        .unwrap_or_default()
        .to_owned();
    for (format, expected) in [("apa", "(Vale & Øster, 2024)"), ("pandoc", "[@vale2024]")] {
        let (code, out, err) = cli(&engine, &["cite", &row, "--format", format]);
        matrix.check(
            setup,
            "cli",
            &format!("{format}: the search row"),
            &shown(code, &out, &err),
            equal(out.trim_end(), expected),
        );
    }
    let reply = mcp_tool(&engine, "search", json!({"query":"lanterns edge"}));
    let reference = reply["structuredContent"]["hits"][0]["ref"].clone();
    let reply = mcp_tool(&engine, "cite", json!({"items":[{"ref":reference}],"style":"apa"}));
    matrix.check(
        setup,
        "mcp",
        "apa: the search row",
        &reply.to_string(),
        equal(
            reply["structuredContent"]["text"].as_str().unwrap_or_default(),
            "(Vale & Øster, 2024)",
        ),
    );
    let (code, out, err) = cli(&engine, &["cite", "vale2024", "--format", "apa"]);
    matrix.check(
        setup,
        "cli",
        "apa: the shared key",
        &shown(code, &out, &err),
        equal(out.trim_end(), "(Vale & Øster, 2024)"),
    );
    let (code, out, err) = cli(&engine, &["cite", "vale2024", "--format", "pandoc"]);
    matrix.check(
        setup,
        "cli",
        "pandoc: the shared key",
        &shown(code, &out, &err),
        equal(out.trim_end(), "[@vale2024]"),
    );
    let reply = mcp_tool(&engine, "cite", json!({"items":[{"ref":"vale2024"}],"style":"apa"}));
    matrix.check(
        setup,
        "mcp",
        "apa: the shared key",
        &reply.to_string(),
        equal(
            reply["structuredContent"]["text"].as_str().unwrap_or_default(),
            "(Vale & Øster, 2024)",
        ),
    );
}

/// The installed program, as a person runs it: its first command starts the
/// shared engine (cold), the next uses it (warm), and an edit on disk shows.
fn installed_program(matrix: &mut Matrix) {
    let home = TestHome::new().unwrap();
    let run = |args: &[&str]| {
        let output = home
            .command(IBIS)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        (
            u8::try_from(output.status.code().unwrap_or(70)).unwrap_or(70),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    let setup = "no library (first run)";
    let (code, out, err) = run(&["search", "lantern"]);
    matrix.check(
        setup,
        "program",
        "search with nothing chosen says how to start",
        &shown(code, &out, &err),
        if code != 0 && out.is_empty() && err.contains("--file") {
            Ok(())
        } else {
            Err("expected a refusal that names --file".into())
        },
    );
    let library = home.path().join("refs.bib");
    std::fs::copy(fixture("matrix/bibtex.bib"), &library).unwrap();
    let file = library.to_str().unwrap();
    let setup = "BibTeX (.bib)";
    // The shared engine's own count of clients and library reads; `None`
    // when no shared engine answers, as when a command ran on its own.
    let endpoint = ibis::daemon::Endpoint::new(&home.config_dir(), Path::new(IBIS), Some(home.runtime_dir())).unwrap();
    let status = || {
        endpoint.connect(Path::new(IBIS)).ok().map(|daemon| {
            let status = daemon.status();
            (status.pid, status.cli_connections, status.library_loads)
        })
    };
    let cold = run(&["cite", "vale2024", "--format", "apa", "--file", file]);
    let after_cold = status();
    matrix.check(
        setup,
        "program, cold",
        "apa",
        &shown(cold.0, &cold.1, &cold.2),
        equal(cold.1.trim_end(), "(Vale & Øster, 2024)"),
    );
    let warm = run(&["cite", "vale2024", "--format", "apa", "--file", file]);
    let after_warm = status();
    matrix.check(
        setup,
        "program, warm",
        "apa: same as cold, from the warm engine without reading again",
        &format!(
            "{} ; engine (pid, clients, reads) {after_cold:?} then {after_warm:?}",
            shown(warm.0, &warm.1, &warm.2)
        ),
        match (after_cold, after_warm) {
            (Some((pid, clients, reads)), Some((same, more, again)))
                if same == pid && more > clients && again == reads =>
            {
                equal(&warm.1, &cold.1)
            }
            _ => Err("expected the same shared engine, one more command and no second read".into()),
        },
    );
    let text = std::fs::read_to_string(&library)
        .unwrap()
        .replace("Vale, Ada and Øster, Åse", "Vale, Ada");
    std::fs::write(&library, text).unwrap();
    let edited = run(&["cite", "vale2024", "--format", "apa", "--file", file]);
    let after_edit = status();
    matrix.check(
        setup,
        "program, warm",
        "apa: an edit on disk shows",
        &format!("{} ; engine {after_edit:?}", shown(edited.0, &edited.1, &edited.2)),
        match (after_warm, after_edit) {
            (Some((pid, ..)), Some((same, ..))) if pid == same => equal(edited.1.trim_end(), "(Vale, 2024)"),
            _ => Err("expected the same shared engine".into()),
        },
    );
    // A folder of PDFs with no reference manager: kept once, then cited.
    let setup = "folder of PDFs";
    let papers = home.path().join("Papers");
    std::fs::create_dir_all(&papers).unwrap();
    let xmp = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">An Invented Atlas of Tides</rdf:li></rdf:Alt></dc:title>
<dc:creator><rdf:Seq><rdf:li>Ada Lee</rdf:li></rdf:Seq></dc:creator></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let pdf = ibis_sources::pdf::read_details::invented_pdf_with_details(
        &["An Invented Atlas of Tides\nAda Lee"],
        &[],
        Some(xmp),
    );
    std::fs::write(papers.join("atlas.pdf"), pdf).unwrap();
    let folder = papers.to_str().unwrap();
    let (code, out, err) = run(&["search", "atlas", "--file", folder]);
    matrix.check(
        setup,
        "program",
        "before Keep: says to keep the folder",
        &shown(code, &out, &err),
        if code != 0 && err.contains("keep") {
            Ok(())
        } else {
            Err("expected a refusal naming Keep".into())
        },
    );
    let (code, out, err) = run(&["sources", "keep", "--file", folder]);
    matrix.check(
        setup,
        "program",
        "sources keep",
        &shown(code, &out, &err),
        if code == 0 { Ok(()) } else { Err("keep failed".into()) },
    );
    let (code, out, err) = run(&["search", "atlas", "--file", folder, "--keys"]);
    let key = out.lines().next().unwrap_or_default().to_owned();
    let (code, out, err) = if key.is_empty() {
        (code, out, err)
    } else {
        run(&["cite", &key, "--file", folder, "--format", "apa"])
    };
    matrix.check(
        setup,
        "program",
        "apa after Keep",
        &shown(code, &out, &err),
        equal(out.trim_end(), "(Lee, n.d.)"),
    );

    let endnote = fixture("endnote/invented.xml");
    let source = format!("endnote={}", endnote.display());
    let (code, out, err) = run(&["search", "invented tides", "--source", &source]);
    matrix.check(
        "EndNote XML export",
        "program",
        "search",
        &shown(code, &out, &err),
        // Exit 1: a note says the hits have no citation key, as EndNote has none.
        if code == 1 && out.contains("Invented tides") {
            Ok(())
        } else {
            Err("expected the invented record".into())
        },
    );
    let (code, out, err) = run(&["search", "invented tides", "--source", &source, "--keys"]);
    matrix.check(
        "EndNote XML export",
        "program",
        "keys: EndNote has none",
        &shown(code, &out, &err),
        if code == 1 && out.is_empty() && err.contains("have no citation key") {
            Ok(())
        } else {
            Err("expected exit 1 saying the hits have no citation key".into())
        },
    );
}

/// Zotero open with its local API, with and without Better BibTeX, with its
/// own citation keys or none, with sharing turned off, and beside the `.bib`
/// Better BibTeX exports from it.
fn zotero(matrix: &mut Matrix) {
    let cases: [(&str, Vec<Value>, Option<Value>, &str); 3] = [
        (
            "Zotero open, own citation key field",
            vec![zotero_item("VALEK234", "vale2024", "Lanterns at the Edge of Maps")],
            None,
            "[@vale2024]",
        ),
        (
            "Zotero open + Better BibTeX keys",
            vec![zotero_item("VALEK234", "", "Lanterns at the Edge of Maps")],
            Some(json!({"VALEK234":"valeLanternsEdgeMaps2024"})),
            "[@valeLanternsEdgeMaps2024]",
        ),
        (
            "Zotero open, no keys at all",
            vec![zotero_item("VALEK234", "", "Lanterns at the Edge of Maps")],
            None,
            "",
        ),
    ];
    for (setup, items, bbt, pandoc) in cases {
        let server = Zotero::start(items, bbt);
        let engine = Engine::with_zotero_port(server.port).unwrap();
        let (code, out, err) = cli(&engine, &["--zotero", "search", "lanterns", "--json"]);
        let reply: Value = serde_json::from_str(&out).unwrap_or_default();
        let reference = reply["data"]["hits"][0]["row"]["reference"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        matrix.check(
            setup,
            "cli",
            "search",
            &shown(code, &out, &err).chars().take(160).collect::<String>(),
            if reference.is_empty() {
                Err("no row".into())
            } else {
                Ok(())
            },
        );
        let (code, out, err) = cli(&engine, &["--zotero", "cite", &reference, "--format", "apa"]);
        matrix.check(
            setup,
            "cli",
            "apa",
            &shown(code, &out, &err),
            equal(out.trim_end(), "(Vale & Øster, 2024)"),
        );
        let (code, out, err) = cli(&engine, &["--zotero", "cite", &reference, "--format", "pandoc"]);
        let check = if pandoc.is_empty() {
            if code != 0 && out.is_empty() {
                Ok(())
            } else {
                Err("expected a refusal: no key".into())
            }
        } else {
            equal(out.trim_end(), pandoc)
        };
        matrix.check(setup, "cli", "pandoc", &shown(code, &out, &err), check);
        let (code, out, err) = cli(&engine, &["--zotero", "cite", &reference, "--format", "scannable-cite"]);
        matrix.check(
            setup,
            "cli",
            "scannable-cite (RTF/ODF Scan)",
            &shown(code, &out, &err),
            if out.contains("zu:0:VALEK234") {
                Ok(())
            } else {
                Err("expected the Zotero item key".into())
            },
        );
        let found = mcp_tool(&engine, "search", json!({"query":"lanterns"}));
        let item = json!([{"ref":found["structuredContent"]["hits"][0]["ref"]}]);
        let reply = mcp_tool(&engine, "cite", json!({"items":item,"format":"pandoc"}));
        let text = reply["structuredContent"]["text"].as_str().unwrap_or_default();
        let check = if pandoc.is_empty() {
            if reply["isError"] == true {
                Ok(())
            } else {
                Err("expected a refusal: no key".into())
            }
        } else {
            equal(text, pandoc)
        };
        matrix.check(setup, "mcp", "pandoc: search, then cite", &reply.to_string(), check);
        unexpected_requests(matrix, setup, &server);
    }

    let setup = "Zotero open, sharing off";
    let server = Zotero::start(
        vec![zotero_item("VALEK234", "vale2024", "Lanterns at the Edge of Maps")],
        None,
    );
    server.sharing_off.store(true, Ordering::Relaxed);
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let (code, out, err) = cli(&engine, &["--zotero", "search", "lanterns"]);
    unexpected_requests(matrix, setup, &server);
    matrix.check(
        setup,
        "cli",
        "search says how to turn sharing on",
        &shown(code, &out, &err),
        if code == 5 && err.contains("Allow other applications") {
            Ok(())
        } else {
            Err("expected exit 5 naming Zotero's setting".into())
        },
    );

    let setup = "Zotero closed or not installed";
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let engine = Engine::with_zotero_port(port).unwrap();
    let (code, out, err) = cli(&engine, &["--zotero", "search", "lanterns"]);
    matrix.check(
        setup,
        "cli",
        "search says Zotero is not answering",
        &shown(code, &out, &err),
        if code == 5 && !err.is_empty() {
            Ok(())
        } else {
            Err("expected exit 5 with a reason".into())
        },
    );

    // Better BibTeX's auto-export of the same library, open beside Zotero.
    let setup = ZOTERO_AND_EXPORT;
    let server = Zotero::start(
        vec![zotero_item("VALEK234", "vale2024", "Lanterns at the Edge of Maps")],
        None,
    );
    let engine = Engine::with_zotero_port(server.port).unwrap().without_file_watches();
    let exported = fixture("matrix/bibtex.bib");
    let file = exported.to_str().unwrap();
    for (format, expected) in [("pandoc", "[@vale2024]"), ("apa", "(Vale & Øster, 2024)")] {
        let (code, out, err) = cli(
            &engine,
            &["--zotero", "--file", file, "cite", "vale2024", "--format", format],
        );
        matrix.check(
            setup,
            "cli",
            &format!("{format}: the key both hold"),
            &shown(code, &out, &err),
            equal(out.trim_end(), expected),
        );
    }
    unexpected_requests(matrix, setup, &server);
}

/// Ibis asked the stand-in only what Zotero and Better BibTeX answer.
fn unexpected_requests(matrix: &mut Matrix, setup: &str, server: &Zotero) {
    let odd = server.unexpected.lock().unwrap().join("; ");
    matrix.check(
        setup,
        "fake Zotero",
        "only Zotero's own requests",
        &odd,
        if odd.is_empty() {
            Ok(())
        } else {
            Err("unexpected requests".into())
        },
    );
}

/// Arguments, exit status, stdout and a part of stderr.
type ClosedCase = (&'static [&'static str], u8, &'static str, &'static str);

/// Zotero installed and closed: Ibis reads a private copy of its database, and
/// Better BibTeX's own store where Zotero 7 last opened it.
fn zotero_closed(matrix: &mut Matrix) {
    let closed = "Zotero closed, its database";
    let seven = "Zotero 7 closed + Better BibTeX store";
    let pending = "Zotero closed + Better BibTeX store not yet migrated";
    // Zotero not running, and no real Zotero can answer while these run.
    let Some(_closed) = hold_closed() else {
        for setup in [closed, seven, pending] {
            matrix.push(
                setup,
                "program",
                "every case",
                "",
                Outcome::Unsupported("not run: Zotero's port is in use"),
            );
        }
        return;
    };
    let schema = include_str!("../../ibis-sources/fixtures/zotero/closed/schema.sql");
    let zotero10 = include_str!("../../ibis-sources/fixtures/zotero/closed/zotero10.sql");
    let zotero7 = format!(
        "{}CREATE TABLE settings(setting TEXT,key TEXT,value,PRIMARY KEY(setting,key));
         INSERT INTO settings VALUES('client','lastVersion','7.0.15');",
        include_str!("../../ibis-sources/fixtures/zotero/closed/zotero7.sql")
    );
    let note = "a library has warnings or could not refresh";
    // (setup, version SQL, Better BibTeX store present, cases)
    let setups: [(&str, &str, bool, &[ClosedCase]); 3] = [
        (
            closed,
            zotero10,
            false,
            &[
                (
                    &["--zotero", "cite", "Synthetic2020", "--format", "apa"],
                    0,
                    "(Example, 2020)",
                    "",
                ),
                (
                    &["--zotero", "cite", "Synthetic2020", "--format", "pandoc"],
                    0,
                    "[@Synthetic2020]",
                    "",
                ),
                // A group item whose key is in Extra, as Better BibTeX 6 pinned it.
                (
                    &["--zotero-group", "4321", "cite", "Synthetic2020", "--format", "pandoc"],
                    0,
                    "[@Synthetic2020]",
                    "",
                ),
            ],
        ),
        (
            seven,
            &zotero7,
            true,
            &[(
                &["--zotero", "cite", "Store2020", "--format", "pandoc"],
                0,
                "[@Store2020]",
                "",
            )],
        ),
        (
            // Better BibTeX 8 has not yet moved its keys into Zotero's field:
            // Ibis keeps Zotero's own key and refuses keys it cannot vouch for.
            pending,
            zotero10,
            true,
            &[
                (
                    &["--zotero", "cite", "Synthetic2020", "--format", "pandoc"],
                    1,
                    "[@Synthetic2020]",
                    note,
                ),
                (
                    &["--zotero-group", "4321", "cite", "Synthetic2020", "--format", "pandoc"],
                    4,
                    "",
                    "no reference has the key 'Synthetic2020'",
                ),
            ],
        ),
    ];
    for (setup, version, store, cases) in setups {
        let home = TestHome::new().unwrap();
        let data = home.path().join("Zotero");
        std::fs::create_dir_all(&data).unwrap();
        let database = rusqlite::Connection::open(data.join("zotero.sqlite")).unwrap();
        database.execute_batch(&format!("{schema}{version}")).unwrap();
        drop(database);
        if store {
            rusqlite::Connection::open(data.join("better-bibtex.sqlite"))
                .unwrap()
                .execute_batch(
                    "CREATE TABLE citationkey (itemID INTEGER PRIMARY KEY, itemKey TEXT, libraryID INTEGER,
                       citationKey TEXT, pinned INTEGER);
                     INSERT INTO citationkey VALUES (10, 'SYNTH001', 1, 'Store2020', 0);",
                )
                .unwrap();
        }
        for (args, exit, expected, said) in cases {
            let case = format!("{} {}", args[..args.len() - 4].join(" "), args[args.len() - 1]);
            let output = home
                .command(IBIS)
                .args(*args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            let code = u8::try_from(output.status.code().unwrap_or(70)).unwrap_or(70);
            let (out, err) = (
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            );
            let check = if code != *exit {
                Err(format!("expected exit {exit}"))
            } else if !err.contains(said) {
                Err(format!("expected it to say `{said}`"))
            } else {
                equal(out.trim_end(), expected)
            };
            matrix.check(setup, "program", &case, &shown(code, &out, &err), check);
            if *said == note && err.contains(note) {
                matrix.confusing(
                    "the warning names no cause or fix: opening Zotero once lets Better BibTeX finish moving its keys",
                );
            }
        }
    }
}

#[test]
fn setup_matrix() {
    let mut matrix = Matrix::default();
    file_libraries(&mut matrix);
    writing_apps(&mut matrix);
    several_libraries(&mut matrix);
    installed_program(&mut matrix);
    zotero(&mut matrix);
    zotero_closed(&mut matrix);
    matrix.finish("setup", KNOWN);
}
