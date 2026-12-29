//! An MCP request and the CLI share the same private addition journal.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use ibis_engine::write::WriteProblem;
use serde_json::{Value, json};

const BIB: &str = "@book{lee2024,\n  title = {An Invented Field Guide},\n  author = {Lee, Ada},\n  year = {2024}\n}\n";

struct Home {
    home: TestHome,
}

impl Home {
    fn new() -> Self {
        let home = TestHome::new().unwrap();
        std::fs::write(home.path().join("refs.bib"), BIB).unwrap();
        Self { home }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.home.command(env!("CARGO_BIN_EXE_ibis"));
        command.args(args).current_dir(self.home.path());
        command
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let output = self.command(args).output().unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (
            output.status.code().unwrap_or(-1),
            text(output.stdout),
            text(output.stderr),
        )
    }

    fn proposal_file(&self, id: &str) -> PathBuf {
        let config = self.home.config_dir();
        config
            .join(ibis_engine::settings::PROFILE)
            .join("proposals")
            .join(format!("{id}.json"))
    }

    /// MCP replies, by request id, to an initialized session sending `calls`.
    fn mcp(&self, args: &[&str], calls: &[serde_json::Value]) -> Vec<serde_json::Value> {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let initialize = serde_json::json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Invented Client", "version": "1"}
        }});
        for message in std::iter::once(&initialize).chain(calls) {
            writeln!(input, "{message}").unwrap();
        }
        drop(input);
        let output = child.wait_with_output().unwrap();
        let mut replies: Vec<serde_json::Value> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        replies.sort_by_key(|reply| reply["id"].as_i64());
        replies
    }
}

fn list(id: i64) -> serde_json::Value {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/list", "params": {}})
}

fn propose(id: i64) -> serde_json::Value {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": "add_reference", "arguments": {
        "fields": {"type": "book", "title": "A Second Invented Guide", "author": [{"family": "Lee", "given": "Ada"}], "issued": {"date-parts": [[2024]]}}
    }}})
}

fn names(reply: &serde_json::Value) -> Vec<String> {
    reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn mcp_paused_client_keeps_only_its_granted_tools() {
    let home = Home::new();
    let dir = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&dir).unwrap();
    let args = ["mcp", "--app-libraries", "--settings-client", "claude-code"];
    let start = |paused, denied: Value| {
        let saved = json!({"schema_version":2,"pause_ai":paused,"ai_search_denied":denied,
            "ai_grants":{"claude-code":{"adding_denied":true}}});
        std::fs::write(dir.join("settings.json"), saved.to_string()).unwrap();
        home.mcp(&args, &[list(1), propose(2)])
    };
    for denied in [json!([]), json!(["claude-code"])] {
        let paused = start(true, denied.clone());
        let instructions = paused[0]["result"]["instructions"].as_str().unwrap();
        assert!(
            instructions.starts_with("The user has paused Ibis") && instructions.contains("Resume AI Access"),
            "{instructions}"
        );
        assert_eq!(
            paused[2]["result"]["structuredContent"]["error"]["code"],
            "invalid-paused"
        );
        let listed = names(&paused[1]);
        assert!(!listed.iter().any(|name| name == "add_reference"));
        assert_eq!(listed.iter().any(|name| name == "search"), denied == json!([]));
        let resumed = start(false, denied);
        assert_eq!(listed, names(&resumed[1]));
        if !listed.iter().any(|name| name == "search") {
            assert!(
                resumed[0]["result"]["instructions"]
                    .as_str()
                    .unwrap()
                    .starts_with("Search and cite is off")
            );
        }
    }
}

#[test]
fn agents_propose_and_the_command_line_shows_and_rejects_but_never_applies() {
    let home = Home::new();
    let replies = home.mcp(&["mcp", "--file", "refs.bib"], &[list(1), propose(2)]);
    assert!(names(&replies[1]).contains(&"add_reference".to_owned()));
    let answer = &replies[2]["result"]["structuredContent"];
    let id = answer["addition"].as_str().unwrap().to_owned();
    assert_eq!(answer["status"], "pending");
    assert_eq!(std::fs::read_to_string(home.home.path().join("refs.bib")).unwrap(), BIB);

    let (status, stdout, _) = home.run(&["proposals", "list"]);
    assert_eq!(status, 0);
    assert!(
        stdout.starts_with(&id) && stdout.contains("pending") && stdout.contains("refs.bib"),
        "{stdout}"
    );
    let (status, stdout, _) = home.run(&["proposals", "show", &id]);
    assert_eq!(status, 0);
    assert!(
        stdout.contains("Invented Client") && stdout.contains("A Second Invented Guide"),
        "{stdout}"
    );
    let (status, _, stderr) = home.run(&["proposals", "apply", &id]);
    assert_eq!(status, 2, "{stderr}");
    let (status, stdout, _) = home.run(&["proposals", "reject", &id]);
    assert_eq!((status, stdout), (0, format!("Declined {id}.\n")));
    let (status, _, stderr) = home.run(&["proposals", "reject", &id]);
    assert_ne!(status, 0);
    assert!(stderr.contains("applied or rejected already"), "{stderr}");
    let (status, _, _) = home.run(&["proposals", "show", "0000000000000000"]);
    assert_ne!(status, 0);
    assert_eq!(std::fs::read_to_string(home.home.path().join("refs.bib")).unwrap(), BIB);
}

#[test]
fn proposal_status_is_scoped_to_the_configured_app_and_grants_stay_local() {
    let home = Home::new();
    let settings = home
        .home
        .config_dir()
        .join(ibis_engine::settings::PROFILE)
        .join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let grants = json!({"ai_grants":{"cursor":{"adding_denied":true}},"attachment_text":["lib_invented"]});
    std::fs::write(&settings, grants.to_string()).unwrap();
    let backup = ibis_engine::settings_backup::export_file(settings, "1").unwrap();
    assert!(!backup.contains("ai_grants") && !backup.contains("lib_invented"));
    let codex = ["mcp", "--file", "refs.bib", "--settings-client", "codex"];
    let response = home.mcp(&codex, &[propose(1)]);
    let id = response[1]["result"]["structuredContent"]["addition"].as_str().unwrap();
    let history = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"additions","arguments":{}}});
    let mine = home.mcp(&codex, std::slice::from_ref(&history));
    assert_eq!(mine[1]["result"]["structuredContent"]["additions"][0]["addition"], id);
    let other = home.mcp(
        &["mcp", "--file", "refs.bib", "--settings-client", "cursor"],
        &[history],
    );
    assert_eq!(other[1]["result"]["structuredContent"]["additions"], json!([]));
}

#[test]
fn no_tool_tells_which_references_exist_after_search_is_turned_off() {
    let home = Home::new();
    let (_, libraries, _) = home.run(&["libraries", "--file", "refs.bib", "--json"]);
    let libraries: Value = serde_json::from_str(&libraries).unwrap();
    let settings = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    let saved = json!({
        "schema_version":2, "ai_search_denied":["codex"], "online_actions":true,
        "attachment_text":[libraries["data"]["libraries"][0]["id"]],
        "ai_grants":{"codex":{"highlights":{"by":"settings","time":1}}},
    });
    std::fs::write(settings.join("settings.json"), saved.to_string()).unwrap();
    let codex = ["mcp", "--file", "refs.bib", "--settings-client", "codex"];
    let listed = names(&home.mcp(&codex, &[list(1)])[1]);
    // What is left works on what the app sends itself.
    assert_eq!(listed.iter().find(|name| *name == "search"), None);
    assert!(listed.iter().any(|name| name == "lookup"), "{listed:?}");
    let call = |id, name, arguments: &Value| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}});
    for (name, arguments) in [
        ("add_reference", json!({"fields":{"type":"book","title":"KEY"}})),
        ("read", json!({"attachment":"KEY"})),
        ("propose_insert", json!({"refs":["KEY"]})),
        ("propose_export", json!({"refs":["KEY"]})),
        ("attachments", json!({"ref":"KEY"})),
        ("highlights", json!({"ref":"KEY"})),
        ("index_pdfs", json!({"ref":"KEY"})),
    ] {
        assert!(!listed.iter().any(|listed| listed == name), "{name}");
        for key in ["lee2024", "absent"] {
            let arguments = serde_json::from_str(&arguments.to_string().replace("KEY", key)).unwrap();
            let replies = home.mcp(&codex, &[call(1, name, &arguments)]);
            assert_eq!(
                replies[1]["result"]["structuredContent"]["error"]["code"], "invalid-search-disabled",
                "{name} {key}: {}",
                replies[1]
            );
        }
    }
    // A prompt leads to those tools, so it names the same switch, not a pause.
    let prompts = home.mcp(
        &codex,
        &[json!({"jsonrpc":"2.0","id":1,"method":"prompts/list","params":{}})],
    );
    let message = prompts[1]["error"]["message"].as_str().unwrap();
    assert!(message.starts_with("Search and cite is off"), "{message}");
    let checked = home.mcp(&codex, &[call(1, "check_identifiers", &json!({}))]);
    assert_eq!(
        checked[1]["result"]["structuredContent"]["error"]["code"], "invalid-search-disabled",
        "{}",
        checked[1]
    );
}

#[test]
fn with_search_off_an_online_check_takes_only_a_value_the_app_sends() {
    let home = Home::new();
    let settings = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    let saved = json!({"schema_version":2, "ai_search_denied":["codex"], "online_actions":true,
        "online_services":["crossref","unpaywall","orcid"], "unpaywall_email":"reader@example.org"});
    std::fs::write(settings.join("settings.json"), saved.to_string()).unwrap();
    let codex = ["mcp", "--file", "refs.bib", "--settings-client", "codex"];
    let bib = home.home.path().join("refs.bib");
    let code = |name: &str, arguments: &Value| {
        let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}});
        home.mcp(&codex, &[call])[1]["result"]["structuredContent"]["error"]["code"].clone()
    };
    let listed = home.mcp(&codex, &[list(1)])[1]["result"]["tools"].clone();
    let input = |name: &str| {
        let tool = listed.as_array().unwrap().iter().find(|tool| tool["name"] == name);
        tool.map(|tool| tool["inputSchema"].clone())
    };
    for name in ["check_identifiers", "suggest_names"] {
        assert_eq!(input(name), None, "{name} reads only libraries and files");
    }
    let checks = ["retraction_check", "open_access"];
    for name in checks {
        let input = input(name).unwrap();
        assert_eq!(
            input["properties"].as_object().unwrap().keys().collect::<Vec<_>>(),
            ["identifier"]
        );
        assert_eq!(input["required"], json!(["identifier"]));
    }
    for name in checks.into_iter().chain(["check_identifiers", "suggest_names"]) {
        for arguments in [
            json!({}),
            json!({"library":"absent"}),
            json!({"path":bib}),
            json!({"path":home.home.path().join("draft.md")}),
        ] {
            assert_eq!(code(name, &arguments), "invalid-search-disabled", "{name} {arguments}");
        }
    }
    for name in checks {
        for arguments in [
            json!({"identifier":null}),
            json!({"identifier":["10.5555/invented"]}),
            json!({"identifier":"10.5555/invented","path":bib}),
            json!({"path":"refs.bib"}),
        ] {
            assert_eq!(code(name, &arguments), "invalid-target", "{name} {arguments}");
        }
        // Nothing is sent for what is no DOI.
        let one = json!({"identifier":"not one"});
        assert_eq!(code(name, &one), "online-input", "{name}");
    }
}

/// A check that would only say its service is off is not offered.
#[test]
fn an_online_check_is_offered_only_while_its_service_is_on() {
    let home = Home::new();
    let settings = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    for (services, offered) in [
        (json!([]), vec!["check_identifiers"]),
        (json!(["crossref"]), vec!["check_identifiers", "retraction_check"]),
        (json!(["orcid"]), vec!["check_identifiers", "suggest_names"]),
        (json!(["unpaywall"]), vec!["check_identifiers", "open_access"]),
    ] {
        let saved = json!({"schema_version":2, "online_actions":true, "online_services":services,
            "unpaywall_email":"reader@example.org"});
        std::fs::write(settings.join("settings.json"), saved.to_string()).unwrap();
        let listed = names(&home.mcp(&["mcp", "--file", "refs.bib"], &[list(1)])[1]);
        let mut checks: Vec<_> = ["check_identifiers", "open_access", "retraction_check", "suggest_names"]
            .into_iter()
            .filter(|name| listed.iter().any(|listed| listed == name))
            .collect();
        checks.sort_unstable();
        assert_eq!(checks, offered, "{services}");
    }
}

/// A tool that works without search takes only text and one value. A new kind
/// of argument belongs here once it can't name something of the person's.
#[test]
fn a_tool_offered_without_search_names_no_file_or_reference() {
    let home = Home::new();
    let settings = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    let saved = json!({"schema_version":2, "ai_search_denied":["codex"], "online_actions":true});
    std::fs::write(settings.join("settings.json"), saved.to_string()).unwrap();
    let replies = home.mcp(&["mcp", "--file", "refs.bib", "--settings-client", "codex"], &[list(1)]);
    for tool in replies[1]["result"]["tools"].as_array().unwrap() {
        for name in tool["inputSchema"]["properties"]
            .as_object()
            .into_iter()
            .flat_map(|fields| fields.keys())
        {
            assert!(
                ["identifier", "style", "url"].contains(&name.as_str()),
                "{} takes {name}",
                tool["name"]
            );
        }
    }
}

#[test]
fn mcp_keeps_the_choose_library_recovery_until_a_library_is_named() {
    let home = Home::new();
    std::fs::write(home.home.path().join("other.bib"), BIB.replace("lee2024", "other2024")).unwrap();
    let mcp = ["mcp", "--file", "refs.bib", "--file", "other.bib"];
    let mut call = propose(1);
    let replies = home.mcp(&mcp, std::slice::from_ref(&call));
    let result = &replies[1]["result"];
    assert_eq!(result["isError"], true);
    assert_eq!(
        result["structuredContent"]["error"],
        json!(WriteProblem::NoTarget.problem())
    );

    let listed = home.mcp(
        &mcp,
        &[json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "libraries", "arguments": {}}})],
    );
    let libraries = listed[1]["result"]["structuredContent"]["libraries"]
        .as_array()
        .unwrap();
    assert_eq!(libraries.len(), 2);
    call["params"]["arguments"]["library"] = libraries[0]["id"].clone();
    let replies = home.mcp(&mcp, &[call]);
    assert_eq!(replies[1]["result"]["structuredContent"]["status"], "pending");
}

/// The app is told which projects it may add to, and only those.
#[test]
fn an_unknown_project_is_answered_with_the_ones_that_take_additions() {
    let Some(ability) = crate::changes_a_project() else {
        return;
    };
    let tool = ability.id.replace('-', "_");
    let home = Home::new();
    let settings = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    let bib = home.home.path().join("refs.bib");
    let ask = |writings: Value| {
        let saved = json!({"schema_version":2, "writings":writings});
        std::fs::write(settings.join("settings.json"), saved.to_string()).unwrap();
        let call = |id, name: &str, arguments: Value| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}});
        let replies = home.mcp(
            &["mcp", "--file", "refs.bib"],
            &[
                call(1, "libraries", json!({})),
                call(2, &tool, json!({"project":"Unknown","refs":["lee2024"]})),
            ],
        );
        (
            replies[1]["result"]["structuredContent"]["projects"].clone(),
            replies[2]["result"]["content"][0]["text"].as_str().unwrap().to_owned(),
        )
    };
    let project = |name: &str, appends: bool| json!({"name":name,"format":"pandoc","bibliography":bib,"append_to_bibliography":appends});
    let (projects, said) = ask(json!([project("Thesis", true), project("Private", false)]));
    assert_eq!(projects, json!(["Thesis"]));
    assert!(said.contains("Thesis") && !said.contains("Private"), "{said}");
    let (projects, said) = ask(json!([project("Private", false)]));
    assert_eq!(projects, json!([]));
    assert!(!said.contains("Private"), "{said}");
}

#[test]
fn mcp_keeps_the_named_field_in_the_problem_and_the_error_text() {
    let home = Home::new();
    let mut call = propose(1);
    call["params"]["arguments"]["fields"]["note"] = json!("Invented note");
    let replies = home.mcp(&["mcp", "--file", "refs.bib"], &[call]);
    let result = &replies[1]["result"];
    assert_eq!(result["isError"], true);
    assert_eq!(
        result["structuredContent"]["error"],
        json!({
            "code": "invalid",
            "focus": "request",
            "message": {"id": "refusal-invalid-field", "args": {"field": "note"}},
            "recovery": {"action": "edit-input"},
        })
    );
    let words = result["content"][0]["text"].as_str().unwrap();
    assert!(words.contains("`note` can’t be used in a proposal."), "{words}");
}

#[test]
fn cli_unknown_proposal_preserves_the_problem_and_points_to_the_list() {
    let home = Home::new();
    let (status, stdout, stderr) = home.run(&["proposals", "show", "0000000000000000", "--json"]);
    assert_eq!(status, 4);
    let error = &serde_json::from_str::<Value>(&stdout).unwrap()["error"];
    assert_eq!(*error, json!(WriteProblem::UnknownProposal.problem()));
    assert_eq!(error["recovery"]["action"], "list-proposals");
    assert!(stderr.contains("`ibis proposals list`"), "{stderr}");
    assert_eq!(home.run(&["proposals", "list"]).0, 0);
}

#[test]
fn cli_corrupt_proposal_keeps_its_exit_category_and_can_be_proposed_again() {
    let home = Home::new();
    let mcp = ["mcp", "--file", "refs.bib"];
    let replies = home.mcp(&mcp, &[propose(1)]);
    let id = replies[1]["result"]["structuredContent"]["addition"].as_str().unwrap();
    let path = home.proposal_file(id);
    assert!(path.is_file());
    std::fs::write(path, "{").unwrap();
    for action in ["show", "reject"] {
        let (status, stdout, stderr) = home.run(&["proposals", action, id, "--json"]);
        assert_eq!(status, 5);
        let error = &serde_json::from_str::<Value>(&stdout).unwrap()["error"];
        assert_eq!(*error, json!(WriteProblem::ProposalUnreadable.problem()));
        assert_eq!(error["recovery"]["action"], "propose-again");
        assert!(
            stderr.contains("Ask the app that made it to propose the change again."),
            "{stderr}"
        );
    }
    let replies = home.mcp(&mcp, &[propose(1)]);
    let replacement = replies[1]["result"]["structuredContent"]["addition"].as_str().unwrap();
    assert_ne!(replacement, id);
    assert_eq!(home.run(&["proposals", "show", replacement]).0, 0);
    assert_eq!(home.run(&["proposals", "reject", replacement]).0, 0);
    let (status, stdout, _) = home.run(&["proposals", "reject", replacement, "--json"]);
    assert_eq!(status, 3);
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["error"],
        json!(WriteProblem::Decided.problem())
    );
}

#[test]
fn proposed_edits_are_opt_in_scoped_and_never_applied_by_mcp_or_cli() {
    let home = Home::new();
    let args = ["mcp", "--app-libraries", "--settings-client", "codex"];
    let dir = home.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&dir).unwrap();
    let bib = home.home.path().join("refs.bib");
    let mut settings = json!({"schema_version":2,"online_actions":false,"library":{"bibtex":bib}});
    let save = |value: &Value| std::fs::write(dir.join("settings.json"), value.to_string()).unwrap();
    save(&settings);
    let call = |id: u64, name: &str, arguments: Value| {
        json!({
            "jsonrpc":"2.0", "id":id, "method":"tools/call", "params":{"name":name,"arguments":arguments}
        })
    };
    let replies = home.mcp(
        &args,
        &[
            list(1),
            call(2, "search", json!({"query":"Guide"})),
            call(3, "libraries", json!({})),
        ],
    );
    let library = &replies[3]["result"]["structuredContent"]["libraries"][0]["id"];
    assert!(!names(&replies[1]).contains(&"propose_edit".into()));
    let reference = replies[2]["result"]["structuredContent"]["hits"][0]["ref"]
        .as_str()
        .unwrap();
    let edit = |id, reference: &str| {
        call(
            id,
            "propose_edit",
            json!({"ref":reference, "field":"year", "value":"2025"}),
        )
    };
    settings["ai_grants"] = json!({"codex":{"edits":[library,{"by":"settings","time":1}]}});
    save(&settings);
    let others = home.mcp(&["mcp", "--app-libraries", "--settings-client", "cursor"], &[list(1)]);
    assert!(!names(&others[1]).contains(&"propose_edit".into()));
    let replies = home.mcp(&args, &[list(1), edit(2, "lee2024"), edit(3, reference)]);
    let tools = names(&replies[1]);
    assert!(tools.contains(&"propose_edit".into()));
    assert!(
        !tools
            .iter()
            .any(|tool| tool.contains("apply") || tool.contains("approve"))
    );
    assert_eq!(replies[2]["result"]["isError"], true);
    let answer = &replies[3]["result"]["structuredContent"];
    let id = answer["proposal"].as_str().unwrap_or_else(|| panic!("{answer}"));
    assert!(!answer.to_string().contains("refs.bib"));
    let (code, before, _) = home.run(&["proposals", "show", id]);
    assert_eq!(code, 0);
    assert!(
        before.contains("lee2024") && before.contains("{2024} → {2025}"),
        "{before}"
    );
    assert_ne!(home.run(&["proposals", "apply", id]).0, 0);
    assert_eq!(home.run(&["proposals", "reject", id]).0, 0);
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), BIB);
}
