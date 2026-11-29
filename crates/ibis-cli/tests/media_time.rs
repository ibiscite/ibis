use serde_json::{Value, json};
use std::process::{Command, Output};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn ibis(args: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_ibis"))
        .args(args)
        .args([
            "--file",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/media-time.csl.json"),
        ])
        .env("LC_ALL", "en_US.UTF-8")
        .output()
}

fn search(query: &str, shorthand: bool) -> Result<Value> {
    let mut args = vec!["search", query, "--json"];
    if shorthand {
        args.push("--shorthand");
    }
    let output = ibis(&args)?;
    assert!(output.status.success(), "{query}: {output:?}");
    Ok(serde_json::from_slice::<Value>(&output.stdout)?["data"].clone())
}

#[test]
fn media_shorthand_finds_times_and_keeps_literal_titles_and_dates() -> Result {
    for (query, key, time) in [
        ("Coastal Field Film 12:34", "coastal-video", "12:34"),
        ("see Coastal Field Audio, 1:02:03", "coastal-audio", "1:02:03"),
    ] {
        let data = search(query, true)?;
        assert_eq!(
            data["shorthand"]["locator"]["locator"],
            json!({"term":"timestamp","value":time})
        );
        assert_eq!(data["hits"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            data["hits"][0]["item"]["object"]["data"]["citation_keys"][0]["value"],
            key
        );
    }
    assert_eq!(
        search("see Coastal Field Audio, 1:02:03", true)?["shorthand"]["prefix"],
        "see"
    );

    for query in [
        "Coastal Field Film 08:15",
        "Coastal Notebook 12:34",
        "Coastal Field Film 12:60",
        "Coastal Field Audio 1:60:03",
        "Coastal Field Film 2024",
    ] {
        let data = search(query, true)?;
        assert!(data.get("shorthand").is_none(), "{query}: {data}");
        assert!(data.get("kept_words").is_none(), "{query}: {data}");
        assert_eq!(data["hits"], search(query, false)?["hits"], "{query}");
    }
    let literal = search("Coastal Field Film 08:15", true)?;
    assert_eq!(
        literal["hits"][0]["item"]["object"]["data"]["csl"]["title"],
        "Coastal Field Film 08:15"
    );
    let page = search("Coastal Notebook, 12", true)?;
    assert_eq!(
        page["shorthand"]["locator"]["locator"],
        json!({"term":"page","value":"12"})
    );
    Ok(())
}

#[test]
fn media_citations_keep_the_timestamp_or_refuse_the_output() -> Result {
    for (key, time, format, expected) in [
        ("coastal-video", "12:34", "apa", "(Coastal Lab, 2024, 12:34)\n"),
        ("coastal-audio", "1:02:03", "apa", "(Coastal Lab, 2024, 1:02:03)\n"),
        (
            "coastal-video",
            "12:34",
            "pandoc",
            "[@coastal-video, timestamp 12:34]\n",
        ),
    ] {
        let output = ibis(&["cite", key, "--locator", time, "--format", format])?;
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
    }
    for format in ["keys", "ascii-doc", "scannable-cite", "ieee"] {
        let normal = ibis(&["cite", "coastal-video", "--locator", "12:34", "--format", format])?;
        assert_eq!(normal.status.code(), Some(3), "{normal:?}");
        assert!(normal.stdout.is_empty(), "{normal:?}");
        assert!(
            String::from_utf8_lossy(&normal.stderr).contains("cannot include a timestamp"),
            "{normal:?}"
        );
    }
    let mixed = ibis(&[
        "cite",
        "coastal-notebook",
        "coastal-video",
        "--locator",
        "timestamp 12:34",
        "--format",
        "keys",
        "--json",
    ])?;
    assert_eq!(mixed.status.code(), Some(3), "{mixed:?}");
    let refused: Value = serde_json::from_slice(&mixed.stdout)?;
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["error"]["message"]["id"], "problem-unsupported-timestamp");
    assert!(refused.get("data").is_none(), "{refused}");

    for time in ["12:60", "timestamp 1:60:03"] {
        let invalid = ibis(&["cite", "coastal-video", "--locator", time, "--style", "apa"])?;
        assert_eq!(invalid.status.code(), Some(2), "{invalid:?}");
        assert!(invalid.stdout.is_empty(), "{invalid:?}");
    }
    Ok(())
}
