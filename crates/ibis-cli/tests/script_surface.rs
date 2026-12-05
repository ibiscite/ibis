//! The executable's contract for scripts, using invented homes and real pipes.
#![cfg(test)]
use ibis_core::contract::ExitCode;
use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::{
    fmt::Write as _,
    io::{Write as _, pipe},
    process::{Command, Stdio},
};

const IBIS: &str = env!("CARGO_BIN_EXE_ibis");

#[test]
fn closed_stdout_is_success_for_search_help_and_schema() {
    let home = TestHome::new().unwrap();
    let file = home.path().join("invented.bib");
    let mut bib = String::new();
    let title = "An invented survey of lanterns in a fictional town, with descriptions of the different colours, shapes, materials and glass patterns";
    for index in 0..2_000 {
        writeln!(bib, "@misc{{lantern{index}, title={{{title} in quarter {index}}}}}").unwrap();
    }
    std::fs::write(&file, bib).unwrap();

    for json in [false, true] {
        let search = || {
            let mut command = home.command(IBIS);
            command
                .args(["search", "lanterns", "--limit", "1000", "--file"])
                .arg(&file);
            if json {
                command.arg("--json");
            }
            command
        };
        let full = search().output().unwrap();
        assert!(full.status.success(), "{:?}", full.stderr);
        assert!(full.stdout.len() > 128 * 1024, "{} bytes", full.stdout.len());
        assert_stdout_can_close(search());
    }

    for option in ["--help", "schema"] {
        let mut command = home.command(IBIS);
        command.arg(option);
        assert_stdout_can_close(command);
    }
}

fn assert_stdout_can_close(mut command: Command) {
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    let output = command.stdout(Stdio::from(writer)).output().unwrap();
    assert_eq!(output.status.code(), Some(i32::from(ExitCode::Ok.value())));
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
}

#[test]
fn closed_stderr_preserves_usage_status() {
    let home = TestHome::new().unwrap();
    let (reader, writer) = pipe().unwrap();
    drop(reader);
    let output = home
        .command(IBIS)
        .arg("--definitely-not-an-option")
        .stderr(Stdio::from(writer))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(i32::from(ExitCode::Usage.value())));
    assert!(output.stdout.is_empty());
}

#[test]
fn closed_stdout_ends_stdio_protocol_commands_successfully() {
    let home = TestHome::new().unwrap();
    let request = json!({"jsonrpc":"2.0","id":1,"method":"invented"});
    let mut framed = Vec::new();
    ibis_engine::protocol::write_frame(&mut framed, &request).unwrap();
    let mcp = format!("{request}\n");
    for (args, input) in [
        (&["serve", "--stdio"][..], framed.as_slice()),
        (&["mcp"][..], mcp.as_bytes()),
    ] {
        let (reader, mut writer) = pipe().unwrap();
        writer.write_all(input).unwrap();
        drop(writer);
        let mut command = home.command(IBIS);
        command.args(args).stdin(Stdio::from(reader));
        assert_stdout_can_close(command);
    }
}

#[test]
fn help_and_usage_errors_have_one_envelope_at_every_visible_command() {
    fn paths(command: &clap::Command, path: &mut Vec<String>, all: &mut Vec<Vec<String>>) {
        all.push(path.clone());
        for child in command.get_subcommands().filter(|child| !child.is_hide_set()) {
            path.push(child.get_name().to_owned());
            paths(child, path, all);
            path.pop();
        }
    }
    // Help and usage errors run before the serve and mcp protocols start.
    fn check(home: &TestHome, path: &[String]) {
        for (option, code, ok) in [
            ("--definitely-not-an-option", ExitCode::Usage, false),
            ("--help", ExitCode::Ok, true),
        ] {
            let output = home.command(IBIS).args(path).args([option, "--json"]).output().unwrap();
            assert_eq!(output.status.code(), Some(i32::from(code.value())), "{path:?} {option}");
            let stdout = std::str::from_utf8(&output.stdout).unwrap();
            assert!(stdout.ends_with('\n'), "{path:?} {option}");
            assert_eq!(stdout.lines().count(), 1, "{path:?} {option}: {stdout}");
            let envelope: Value = serde_json::from_str(stdout).unwrap();
            assert_eq!(envelope["ibis"], 1, "{path:?} {option}");
            assert_eq!(envelope["ok"], ok, "{path:?} {option}");
            if !ok {
                assert_eq!(envelope["error"]["code"], "usage", "{path:?} {option}");
            }
        }
    }

    let home = TestHome::new().unwrap();
    let mut command = ibis::command();
    command.build();
    let mut all = vec![];
    paths(&command, &mut vec![], &mut all);
    // Each command is its own process, so they run side by side.
    let workers = std::thread::available_parallelism().map_or(4, |count| count.get().min(8));
    std::thread::scope(|scope| {
        for chunk in all.chunks(all.len().div_ceil(workers)) {
            let home = &home;
            scope.spawn(move || chunk.iter().for_each(|path| check(home, path)));
        }
    });
}
