//! RIS exports and the CSV template as a person and a client meet them
//! (#1531): through the command line and the engine contract.
#![cfg(test)]
use ibis_engine::{Cancellation, Engine, Method};
use serde_json::{Value, json};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// The command as a person runs it: exit code, output and errors.
fn run(args: &[&str]) -> (u8, String, String) {
    let (mut output, mut errors) = (vec![], vec![]);
    let code = ibis::run_with(
        Engine::new().unwrap().without_file_watches(),
        args.iter().map(|argument| (*argument).into()).collect(),
        Cursor::new([]),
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

fn call(engine: &Engine, method: Method, params: Value) -> Result<Value, Value> {
    engine
        .dispatch(method, &params, &Cancellation::default())
        .map(|result| result.data)
        .map_err(|error| serde_json::to_value(error).unwrap())
}

fn opened(path: &Path) -> Result<Engine, Value> {
    let engine = Engine::new().unwrap().without_file_watches();
    call(&engine, Method::Libraries, json!({"action":"open-file","path":path}))?;
    Ok(engine)
}

/// The reference a search for `words` finds first.
fn found(engine: &Engine, words: &str) -> Value {
    let hits = call(engine, Method::Search, json!({"query": words})).unwrap();
    hits["hits"][0]["item"]["object"]["data"]["id"].clone()
}

fn cite(engine: &Engine, item: &Value, form: &str, output: Value) -> Value {
    call(
        engine,
        Method::Cite,
        json!({"items":[{"item":item}],"form":form,"output":output}),
    )
    .unwrap()
}

fn apa() -> Value {
    json!({"kind":"csl","style":"apa"})
}

#[test]
fn ris_and_csv_references_format_and_key_output_refuses_them() {
    for path in [fixture("ris/library.ris"), fixture("csv/library.csv")] {
        let engine = opened(&path).unwrap();
        let item = found(&engine, "tides");
        assert_eq!(cite(&engine, &item, "normal", apa())["text"], "(Doe & Roe, 2026)");
        let keys = cite(&engine, &item, "normal", json!({"kind":"key","syntax":"pandoc"}));
        assert_eq!(keys["outcomes"][0]["error"], "missing-key", "{}", path.display());
        assert_eq!(keys["text"], "");
    }
    // An article number must print, or reading it would lose it.
    let engine = opened(&fixture("ris/library.ris")).unwrap();
    let entry = cite(&engine, &found(&engine, "only a number"), "bibliography-only", apa());
    assert!(entry["text"].as_str().unwrap().contains("e1234"), "{entry}");
    // A person searching sees each reference without a key.
    let (code, text, _) = run(&[
        "ibis",
        "search",
        "tides",
        "--file",
        fixture("ris/library.ris").to_str().unwrap(),
    ]);
    assert_eq!(code, 0);
    assert!(text.contains("Invented tides of the northern lake"), "{text}");
}
