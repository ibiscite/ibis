//! MCP uses the same argument and answer types as the CLI and engine.
use super::*;

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        description: "Look up an identifier, public URL or search phrase, or read a pasted citation or reference.",
        input: lookup_input,
        ..tool::<methods::Lookup>("lookup", "Look up a reference")
    },
    tool::<methods::RetractionCheck>("retraction_check", "Check Crossref for updates"),
    tool::<methods::DeadLinkCheck>("dead_link_check", "Check web links"),
    Tool {
        description: "Find an existing Wayback snapshot for a public URL.",
        input: archive_input,
        ..tool::<methods::ArchiveLink>("archive_link", "Find a Wayback snapshot")
    },
    tool::<methods::OpenAccess>("open_access", "Find a free copy with Unpaywall"),
    tool::<methods::CheckIdentifiers>("check_identifiers", "Check DOIs and ISBNs"),
    tool::<methods::SuggestNames>("suggest_names", "Suggest author names from ORCID"),
];

const fn tool<M: Row>(name: &'static str, title: &'static str) -> Tool {
    Tool {
        name,
        ..action::<M>(title, None)
    }
}

fn archive_input() -> Value {
    restricted(Method::ArchiveLink, &["url"])
}

fn lookup_input() -> Value {
    let mut schema = restricted(Method::Lookup, &["identifier", "style"]);
    schema["required"] = json!(["identifier"]);
    schema["properties"]["identifier"] = json!({
        "type": "string", "minLength": 1, "description": "An identifier, public URL, pasted citation or search phrase."
    });
    schema
}
