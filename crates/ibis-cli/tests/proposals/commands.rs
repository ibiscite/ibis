//! Renew with IBIS_BLESS=1 scripts/dev.sh check tests -E 'test(=proposals::commands::command_record)'
#![cfg(test)]
use super::{BIB, Home, Value, json, list};
use ibis_core::contract::Fingerprint;
use ibis_engine::Method;
use std::collections::BTreeMap;
use std::fs;

// Include hidden commands. Record common options once, checking the local copies
// against the root declaration. clap's Arg equality compares just the id.
fn options(cmd: &clap::Command, path: &str, out: &mut BTreeMap<String, Vec<String>>, libraries: Option<&[String]>) {
    let mut local = Vec::new();
    let lines = out.entry(path.to_owned()).or_default();
    if cmd.is_subcommand_required_set() {
        lines.push("subcommand required".into());
    }
    lines.extend(cmd.get_groups().map(|g| format!("{g:?}")));
    for arg in cmd.get_arguments() {
        let library = arg.get_help_heading() == Some("Libraries");
        if library && !arg.is_global_set() {
            local.push(format!("{arg:?}"));
        }
        if libraries.is_some() && (arg.is_global_set() || library) {
            continue;
        }
        let global = if arg.is_global_set() { " global" } else { "" };
        let required = if arg.is_required_set() { " required" } else { "" };
        let mut line = format!("{arg} {:?}{global}{required}", arg.get_action());
        for alias in arg.get_all_aliases().unwrap_or_default() {
            line.push_str(&format!(" --{alias}"));
        }
        if let Some(short) = arg.get_short() {
            line.push_str(&format!(" -{short}"));
        }
        for default in arg.get_default_values() {
            line.push_str(&format!(" default={}", default.to_string_lossy()));
        }
        for other in cmd.get_arg_conflicts_with(arg) {
            line.push_str(&format!(" conflicts={}", other.get_id()));
        }
        lines.push(line);
    }
    if let Some(expected) = libraries {
        assert_eq!(local, expected, "library options differ for {path}");
    }
    for sub in cmd.get_subcommands() {
        options(sub, &format!("{path} {}", sub.get_name()), out, Some(&local));
    }
}

fn shape(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), shape(v))).collect(),
        Value::Array(rows) => {
            let mut kinds: Vec<_> = rows.iter().map(shape).collect();
            kinds.sort_by_cached_key(Value::to_string);
            kinds.dedup();
            Value::Array(kinds)
        }
        Value::Null => json!("null"),
        Value::Bool(_) => json!("boolean"),
        Value::Number(_) => json!("number"),
        Value::String(_) => json!("string"),
    }
}

fn answers(home: &Home, images: bool) -> (BTreeMap<&'static str, Value>, Value) {
    let dir = home.home.path();
    let pdf = ibis_sources::pdf::invented::invented_pdf(&["An invented brass lantern."], None);
    fs::write(dir.join("guide.pdf"), pdf).unwrap();
    let bib = BIB.replace("year =", "file = {guide.pdf}, year =");
    fs::write(dir.join("refs.bib"), bib).unwrap();
    let paper = "---\nbibliography: refs.bib\n---\nA guide to brass lanterns in invented places [@lee2024].";
    for name in ["paper.md", "source.md"] {
        fs::write(dir.join(name), paper).unwrap();
    }
    let brief = "Vale v. Harbor Lantern Co., 512 U.S. 100, 104 (1994). NCT00000000.";
    fs::write(dir.join("brief.txt"), brief).unwrap();
    let word = crate::office_support::docx("<w:p><w:r><w:t>[@lee2024]</w:t></w:r></w:p>");
    fs::write(dir.join("paper.docx"), word).unwrap();
    fs::write(dir.join("set.json"), "[]").unwrap();
    fs::write(dir.join("extra.bib"), "").unwrap();
    let mut answers = BTreeMap::new();
    let mut undo = String::new();
    let mut library = Value::Null;
    let mut methods = Method::ALL;
    methods.sort_by_key(|m| *m == Method::UndoLookup); // Undo needs the token from Add.
    for method in methods {
        use Method::*;
        let case = match method {
            // These require online services.
            RetractionCheck | OpenAccess | SuggestNames | DeadLinkCheck => continue,
            // Zotero desktop, the private choices request and the shared ability transport.
            ZoteroLink | Choices | Ability => continue,
            Libraries => "libraries",
            Search => "search Guide",
            Show => "show lee2024",
            Cite => "cite lee2024 --format pandoc",
            Lookup => "lookup @book{beacon,title={Beacon},author={Vale},year={2025}}",
            AddLookup => "add @book{beacon,title={Beacon},author={Vale},year={2025}} --bib extra.bib --yes",
            UndoLookup => &format!("undo --yes {undo}"),
            CheckIdentifiers => "check --online identifiers --library",
            Carry => "carry paper.md --from source.md",
            Project => "project refs.bib lee2024",
            Bib => "bib check refs.bib",
            Authorities => "authorities brief.txt",
            Trials => "trials brief.txt",
            Check => "check paper.md",
            Verify => "verify [@lee2024]",
            ImportPreflight => "import-preview refs.bib",
            Format => "format paper.docx --to result.docx",
            CorrectPages => "correct-pages paper.md",
            ReferenceSet => "reference-set set.json --mint lee2024",
            Entry => "entry lee2024",
            Outline => "attachments lee2024",
            Read => "read lee2024",
            FindIn => "find lee2024 brass",
            Quote => "quote lee2024 brass",
            IndexPdfs => "index lee2024",
            IndexStatus => "index-status",
            Highlights => "highlights lee2024",
            PageImage if !images => continue, // Requires the platform page helper.
            PageImage => "page-image lee2024 1",
            Share => "pack lee2024",
            ExportBib => "bib export lee2024 --to out.bib",
            Styles => "styles apa --limit 1",
            Outputs => "outputs",
            Schema => "schema index-status",
            Call => "call outputs",
            Records => {
                r#"call records --params {"records":[{"id":"r","type":"book","title":"Beacon"}],"output":{"kind":"csl","style":"apa"}}"#
            }
            Fields => r#"call fields --params {"app":"word","style":"apa","fields":[]}"#,
            Clues => r#"call clues --params {"clues":["Guide"]}"#,
            Typed => r#"call typed-citations --params {"paragraphs":["Guide"]}"#,
            Placement => {
                r#"call placement --params {"at":{"selection":"caret","paragraph":{"text":"way"},"preceding":"way","outline":[]},"insert":{"kind":"citation","code":"invented","footnote":false}}"#
            }
        };
        let mut args = vec!["--json", "--file", "refs.bib"];
        args.extend(case.split_whitespace());
        let (mut reply, mut err);
        let start = std::time::Instant::now();
        loop {
            let (_, stdout, said) = home.run(&args);
            reply = serde_json::from_str::<Value>(&stdout).unwrap_or_else(|_| panic!("{case}: {stdout} {said}"));
            err = said;
            // Its PDF was written a moment ago. Ibis says so while it still reads the text.
            if reply["error"]["code"] != "source-unavailable" || start.elapsed().as_secs() > 30 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(
            reply["ok"] == true && reply.get("data").is_some(),
            "{case}: {reply} {err}"
        );
        if method == Libraries {
            library = reply["data"]["libraries"][0]["id"].clone();
        }
        if method == AddLookup {
            undo = reply["data"]["undo"].as_str().unwrap().into();
        }
        answers.insert(method.as_str(), shape(&reply));
    }
    (answers, library)
}

// Pin the complete schema once, then each profile and any narrower inputs.
fn tools(home: &Home, id: Value, record: &mut Value) {
    let dir = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    fs::create_dir_all(&dir).unwrap();
    let bib = home.home.path().join("refs.bib");

    let grant = json!({"by":"settings","time":1});
    let full = ibis::mcp::tool_list();
    for tool in &full {
        let name = tool["name"].as_str().unwrap();
        let key = format!("tool {name}");
        assert!(record.get(&key).is_none(), "duplicate tool {name}");
        let args = &tool["inputSchema"]["properties"];
        let names: Vec<_> = args.as_object().into_iter().flat_map(|map| map.keys()).collect();
        record[key] = json!([names, Fingerprint::of_bytes(tool.to_string().as_bytes())]);
    }
    // Each grant separately on top of search, then all together with and without search.
    let profiles =
        "none search add outputs edit files highlights online crossref orcid unpaywall websites all no-search";
    for profile in profiles.split_whitespace() {
        let has = |what| matches!(profile, "all" | "no-search") || profile == what;
        let search = !matches!(profile, "none" | "no-search");
        let mut grants = json!({"adding_denied":!has("add"),"outputs_denied":!has("outputs")});
        if has("edit") {
            grants["edits"] = json!([id, grant]);
        }
        if has("highlights") {
            grants["highlights"] = grant.clone();
        }
        let services: Vec<_> = ["crossref", "orcid", "unpaywall", "websites"]
            .into_iter()
            .filter(|s| has(s))
            .collect();
        let saved = json!({"schema_version":2,"library":{"bibtex":bib},"ai_grants":{"codex":grants},
            "ai_search_denied":if search {json!([])}else{json!(["codex"])},
            "attachment_text":if has("files")||has("highlights"){json!([id])}else{json!([])},
            "online_actions":has("online")||!services.is_empty(),"online_services":services,
            "unpaywall_email":"reader@example.org"});
        fs::write(dir.join("settings.json"), saved.to_string()).unwrap();
        let replies = home.mcp(&["mcp", "--app-libraries", "--settings-client", "codex"], &[list(1)]);
        let mut offered = BTreeMap::new();
        for tool in replies[1]["result"]["tools"].as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            let original = full.iter().find(|t| t["name"] == name).unwrap();
            assert_eq!(tool["description"], original["description"], "{profile} {name}");
            let input = &tool["inputSchema"];
            let schema = if input == &original["inputSchema"] {
                json!("full")
            } else {
                input.clone()
            };
            assert!(offered.insert(name, schema).is_none());
        }
        record[format!("profile {profile}")] = json!(offered);
    }
}

#[test]
fn command_record() {
    let home = Home::new();
    let mut root = ibis::command();
    root.build();
    let mut commands = BTreeMap::new();
    options(&root, "ibis", &mut commands, None);
    for args in [
        "correct-pages paper.md --apply example",
        "correct-pages paper.md --to new.md",
        "search",
        "search Guide --keys --json",
        "word insert key --with-app",
    ] {
        assert!(
            root.clone()
                .try_get_matches_from(std::iter::once("ibis").chain(args.split_whitespace()))
                .is_err(),
            "{args}"
        );
    }
    // The private Word handoff has one extra flag on each of these systems.
    for (present, cmd, flag, requires) in [
        (
            cfg!(windows),
            "insert --with-app",
            "document-digest",
            "--window-handle 1",
        ),
        (cfg!(target_os = "macos"), "refresh", "style-window", "--style apa"),
    ] {
        if present {
            let alone = format!("ibis word {cmd} --{flag} example");
            assert!(root.clone().try_get_matches_from(alone.split_whitespace()).is_err());
            root.clone()
                .try_get_matches_from(format!("{alone} {requires}").split_whitespace())
                .unwrap();
            let lines = commands
                .get_mut(&format!("ibis word {}", cmd.split_whitespace().next().unwrap()))
                .unwrap();
            let expected = format!("--{flag} <{flag}> Set");
            lines.remove(lines.iter().position(|s| s == &expected).unwrap());
        }
    }
    let images = cfg!(windows) || cfg!(target_os = "linux") && ibis_os::tools::find("pdftoppm").is_some();
    let (answers, id) = answers(&home, images);
    let mut data = json!(commands);
    for (name, reply) in answers {
        data[format!("answer {name}")] = reply;
    }
    tools(&home, id, &mut data);
    let file = "tests/commands.json";
    let expected: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    // Without the page helper, what only it can answer stays as it was recorded.
    if !images {
        data["answer page-image"] = expected["answer page-image"].clone();
        for (key, profile) in data.as_object_mut().unwrap() {
            if let Some(image) = expected[key].get("page_image")
                && key.starts_with("profile ")
            {
                profile["page_image"] = image.clone();
            }
        }
    }
    if expected != data {
        for (sign, from, to) in [("-", &expected, &data), ("+", &data, &expected)] {
            for (key, row) in from.as_object().unwrap() {
                if to.get(key) != Some(row) {
                    eprintln!("{sign} {key} {row}");
                }
            }
        }
        assert!(
            std::env::var("IBIS_BLESS").as_deref() == Ok("1"),
            "{file} changed. The first line of tests/proposals/commands.rs renews it"
        );
        let rows: Vec<_> = data
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, row)| format!("  {key:?}: {row}"))
            .collect();
        fs::write(file, format!("{{\n{}\n}}\n", rows.join(",\n"))).unwrap();
    }
}
