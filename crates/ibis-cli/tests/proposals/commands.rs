//! Renew with IBIS_BLESS=1 scripts/dev.sh check tests -E 'test(=proposals::commands::command_record)'
#![cfg(test)]
use super::{BIB, Home, Value, json, list};
use ibis_engine::Method;
use std::collections::BTreeMap;
use std::fs;

// docs/cli.md already checks help. Include hidden commands here and list globals once.
fn options(cmd: &clap::Command, path: &str, out: &mut BTreeMap<String, Vec<String>>) {
    let lines = out.entry(path.to_owned()).or_default();
    if cmd.is_subcommand_required_set() {
        lines.push("subcommand required".into());
    }
    lines.extend(cmd.get_groups().map(|g| format!("{g:?}")));
    for arg in cmd.get_arguments().filter(|a| path == "ibis" || !a.is_global_set()) {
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
        // Clap has no getters for requires, required_if and required_unless.
        let debug = format!("{arg:?}");
        let (_, tail) = debug.rsplit_once(", requires: ").unwrap();
        let (rules, _) = tail.split_once(", short: ").unwrap();
        let (requires, rest) = rules.split_once(", r_ifs: ").unwrap();
        let (when, unless) = rest.split_once(", r_unless: ").unwrap();
        for (rule, values) in [
            ("requires", requires),
            ("required-if", when),
            ("required-unless", unless),
        ] {
            if values != "[]" {
                line.push_str(&format!(" {rule}={values}"));
            }
        }
        lines.push(line);
    }
    for sub in cmd.get_subcommands() {
        options(sub, &format!("{path} {}", sub.get_name()), out);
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
            RetractionCheck | OpenAccess | SuggestNames | DeadLinkCheck | ArchiveLink => continue,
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
        let (_, stdout, err) = home.run(&args);
        let reply: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{case}: {stdout} {err}"));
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

// gen.mjs records full tools. Record membership and only the inputs that narrow here.
fn tools(home: &Home, id: Value) -> Value {
    let dir = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    fs::create_dir_all(&dir).unwrap();
    let bib = home.home.path().join("refs.bib");

    let grant = json!({"by":"settings","time":1});
    let full: Vec<Value> = serde_json::from_str(include_str!("../../../../fixtures/mcp-tools.json")).unwrap();
    let mut tools = json!({});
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
        tools[profile] = json!(offered);
    }
    tools
}

#[test]
fn command_record() {
    let home = Home::new();
    let mut root = ibis::command();
    root.build();
    let mut commands = BTreeMap::new();
    options(&root, "ibis", &mut commands);
    // The private Word handoff has one extra flag on each of these systems.
    for (present, cmd, flag, requires) in [
        (cfg!(windows), "ibis word insert", "document-digest", "window-handle"),
        (cfg!(target_os = "macos"), "ibis word refresh", "style-window", "style"),
    ] {
        if present {
            let lines = commands.get_mut(cmd).unwrap();
            let expected = format!(r#"--{flag} <{flag}> Set requires=[(IsPresent, "{requires}")]"#);
            lines.remove(lines.iter().position(|s| s == &expected).unwrap());
        }
    }
    let images = cfg!(windows) || cfg!(target_os = "linux") && ibis_os::tools::find("pdftoppm").is_some();
    let (answers, id) = answers(&home, images);
    let data = json!({"commands":commands,"answers":answers,"tools":tools(&home,id)});
    let text = serde_json::to_string_pretty(&data).unwrap() + "\n";
    let file = "tests/commands.json";
    if std::env::var("IBIS_BLESS").as_deref() == Ok("1") {
        assert!(images, "Renew on a machine with the page helper");
        fs::write(file, &text).unwrap();
    }
    let mut expected: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    if !images {
        expected["answers"].as_object_mut().unwrap().remove("page-image");
        for profile in expected["tools"].as_object_mut().unwrap().values_mut() {
            profile.as_object_mut().unwrap().remove("page_image");
        }
    }
    let expected = serde_json::to_string_pretty(&expected).unwrap() + "\n";
    if expected != text {
        let line = expected.lines().zip(text.lines()).take_while(|(a, b)| a == b).count() + 1;
        panic!("{file} changed at line {line}. See tests/proposals/commands.rs to renew");
    }
}
