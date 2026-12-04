//! Requests recorded from real Cite as You Write clients reach the picker with
//! the output they asked for (#42; fixtures/cayw/README.md).
#![cfg(test)]
use ibis_core::contract::{CitationForm, KeySyntax, OutputSpec};
use ibis_engine::cayw::{self, CaywRequest};
use serde_json::Value;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const PORT: u16 = 23_124;

fn recorded(name: &str) -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/cayw")
        .join(name);
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{error}"));
    let fixture: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{error}"));
    fixture["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|request| request.replace("{port}", &PORT.to_string()))
        .collect()
}

#[test]
fn the_vs_code_citation_picker_gets_each_format_it_offers() {
    let requests = recorded("vscode-zotero-citation-picker.json");
    let key = |syntax, command: Option<&str>| {
        Some(OutputSpec::Key {
            syntax,
            command: command.map(str::to_owned),
        })
    };
    let expected = [
        (key(KeySyntax::Pandoc, Some("bare")), CitationForm::Normal),
        (key(KeySyntax::Pandoc, Some("bare")), CitationForm::Normal),
        (key(KeySyntax::Biblatex, Some("autocite")), CitationForm::Normal),
        (key(KeySyntax::Latex, Some("cite")), CitationForm::Normal),
        (key(KeySyntax::Typst, None), CitationForm::Normal),
        (None, CitationForm::Normal),
        (None, CitationForm::BibliographyOnly),
    ];
    assert_eq!(requests.len(), expected.len());
    for (request, (output, form)) in requests.iter().zip(expected) {
        let Ok(CaywRequest::Pick(pick)) = cayw::parse(request.as_bytes(), PORT, TOKEN) else {
            panic!("refused: {request}");
        };
        let spec = pick.spec("apa");
        assert_eq!(
            (output.unwrap_or(OutputSpec::Csl { style: "apa".into() }), form),
            (spec, pick.form),
            "{request}"
        );
        assert!(!pick.clipboard);
    }
}

#[test]
fn the_same_requests_without_the_token_or_from_a_page_are_refused() {
    for request in recorded("vscode-zotero-citation-picker.json") {
        let untokened = request.replace(&format!("/{TOKEN}"), "");
        assert_eq!(
            cayw::parse(untokened.as_bytes(), PORT, TOKEN),
            Err(cayw::Refusal::Token)
        );
        let from_a_page = request.replacen("\r\n", "\r\nOrigin: https://invented.example\r\n", 1);
        assert_eq!(
            cayw::parse(from_a_page.as_bytes(), PORT, TOKEN),
            Err(cayw::Refusal::Browser)
        );
    }
}

/// The listener answers each recorded request with what the picker chose, in
/// the output the client asked for.
mod over_the_socket {
    use super::{PORT, TOKEN, recorded};
    use ibis_core::contract::OutputSpec;
    use ibis_engine::cayw::{CaywPick, Refusal};
    use ibis_engine::editors::{self, Host, Pending};
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpStream};
    use std::sync::{Arc, Mutex};

    /// A picker that answers at once with the output's id, as if the person
    /// chose one reference.
    #[derive(Default)]
    struct Answering {
        pending: Pending,
        outputs: Mutex<Vec<String>>,
    }

    impl Host for Answering {
        fn pending(&self) -> &Pending {
            &self.pending
        }
        fn ready(&self) -> bool {
            true
        }
        fn output(&self, pick: &CaywPick) -> Result<OutputSpec, Refusal> {
            Ok(pick.spec("apa"))
        }
        fn changed(&self) -> bool {
            if let Some(request) = self.pending.current() {
                self.outputs
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(request.format.clone());
                self.pending.answer(request.id, &format!("cited in {}", request.format));
            }
            true
        }
    }

    #[test]
    fn each_recorded_request_gets_its_citation_back() {
        let host = Arc::new(Answering::default());
        let listening = editors::listen(0, TOKEN.into(), Arc::clone(&host)).unwrap_or_else(|error| panic!("{error}"));
        let port = listening.port();
        for request in recorded("vscode-zotero-citation-picker.json") {
            let request = request.replace(&format!("127.0.0.1:{PORT}"), &format!("127.0.0.1:{port}"));
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap_or_else(|error| panic!("{error}"));
            stream
                .write_all(request.as_bytes())
                .unwrap_or_else(|error| panic!("{error}"));
            let mut text = String::new();
            let _ = stream.read_to_string(&mut text);
            let format = host
                .outputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .last()
                .cloned()
                .unwrap_or_default();
            assert!(
                text.starts_with("HTTP/1.1 200 OK") && text.ends_with(&format!("\r\n\r\ncited in {format}")),
                "{request}: {text}"
            );
        }
        let outputs = host
            .outputs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(
            outputs,
            ["pandoc-bare", "pandoc-bare", "autocite", "cite", "typst", "apa", "apa"],
            "one request each, in the output the client asked for"
        );
    }
}
