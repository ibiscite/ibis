use super::*;

pub(super) fn declare_lookup(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
    .group(clap::ArgGroup::new("lookup-input").args(["identifier", "pdf"]).required(true))
    .arg(Arg::new("identifier").value_name("REFERENCE").help("An identifier, grant:NUMBER (optionally followed by funder:10.13039/ID), software (pypi:NAME, cran:NAME, npm:NAME, github:OWNER/REPO, a Zenodo record or a CITATION.cff path), public URL, legal citation, BibTeX, RIS or CSL JSON, a reference copied from a reference list, title, search phrase or catalogue search (dnb:, bnf:, swisscovery:, canada:, lab:)"))
    .arg(flag("pdf", "FILE").value_parser(clap::value_parser!(PathBuf)))
    .arg(flag("style", "STYLE"))
}

pub(super) fn lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    let given = args.get_one::<String>("identifier").map_or("", String::as_str);
    // The person typed this path here, so it is their choice of file.
    let (identifier, cff) = if given.to_ascii_lowercase().ends_with(".cff") && !given.contains("://") {
        ("", Some(real(std::path::Path::new(given))?))
    } else {
        (given, None)
    };
    Ok(Step::Ask(json!({"identifier": identifier, "cff": cff,
    "pdf": chosen(args, "pdf")?, "style": args.get_one::<String>("style")})))
}

pub(super) fn declare_new_works(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .after_help(
            "Works that cite at least one of the draft's references, the most shared first. OpenAlex gets\n\
             the DOIs of up to 100 references and the date, never the draft, its path or its label.\n\n\
             Example:\n  ibis new-works chapter.docx --since 2026-01-31 --label \"Chapter 2\"",
        )
        .arg(
            Arg::new("document")
                .value_name("MANUSCRIPT")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("The draft in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed"),
        )
        .arg(flag("since", "DATE").required(true).value_parser(|text: &str| {
            ibis_engine::online::baseline(text).ok_or("give a date that has passed, like 2026-01-31")
        }))
        .arg(flag("label", "NAME"))
}

pub(super) fn new_works<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(json!({
        "document": chosen(args, "document")?,
        "since": args.get_one::<String>("since"),
        "label": args.get_one::<String>("label"),
    })))
}

pub(super) fn declare_grant_report(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .after_help(
            "Crossref lists the papers that name the award number. Ibis looks for each in the report by DOI,\n\
             by title and among the references it cites, on this computer. Crossref gets the\n\
             number, and the funder’s DOI if you add it.\n\n\
             Example:\n  ibis grant-report report.docx --grant \"AB-42 funder:10.13039/501100001659\"",
        )
        .arg(
            Arg::new("document")
                .value_name("REPORT")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("The report in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed"),
        )
        .arg(flag("grant", "NUMBER").required(true))
}

pub(super) fn grant_report<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, matches, .. } = run;
    let document = chosen(args, "document")?;
    let grant = args.get_one::<String>("grant");
    // Said before it goes, and never among a program's lines.
    if !matches.get_flag("json") {
        let funder = grant.is_some_and(|grant| grant.contains(" funder:"));
        let id = if funder {
            "cli-grant-sends-funder"
        } else {
            "cli-grant-sends"
        };
        eprintln!("{}", cli(id, &[]));
    }
    Ok(Step::Ask(json!({
        "document": document,
        "grant": grant,
    })))
}

pub(super) fn declare_archive_link(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    subcommand
        .arg(
            Arg::new("url")
                .value_name("URL")
                .required(true)
                .help("The link to find or save a snapshot of"),
        )
        .arg(flag("save", ""))
}

pub(super) fn archive_link<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run { args, .. } = run;
    Ok(Step::Ask(
        json!({"url": args.get_one::<String>("url"), "save": args.get_flag("save")}),
    ))
}

pub(super) fn declare_add_lookup(_: Method, subcommand: Command) -> Command {
    subcommand
        .after_help(
            "Without a REFERENCE, send a CSL-JSON record on stdin. With --choice, send the full ibis lookup --json result instead.\n\n\
         Examples:\n  ibis add 10.1234/lanterns --bib refs.bib\n  ibis add 10.1234/lanterns --to-zotero --yes",
        )
        .arg(
            Arg::new("reference")
                .value_name("REFERENCE")
                .help("What to look up and add: a DOI or another reference `ibis lookup` takes"),
        )
        .arg(
            Arg::new("choice")
                .long("choice")
                .value_name("ID")
                .conflicts_with("reference")
                .help("Choose a record by its exact ID from an ibis lookup --json result on stdin"),
        )
        .group(
            clap::ArgGroup::new("lookup-destination")
                .args(["bib", "to-zotero"])
                .required(true),
        )
        .arg(
            Arg::new("bib")
                .long("bib")
                .value_name("FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Add the record to this BibTeX file"),
        )
        .arg(
            Arg::new("to-zotero")
                .long("to-zotero")
                .action(ArgAction::SetTrue)
                .help("Add the record to Zotero, My Library unless --library names another"),
        )
        .arg(
            Arg::new("library")
                .long("library")
                .value_name("ID")
                .requires("to-zotero")
                .help("The Zotero library to add to, by its id in `ibis libraries`"),
        )
        .arg(
            Arg::new("pdf")
                .long("pdf")
                .value_name("FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Attach this local PDF to the new reference; a BibTeX file gets a copy beside it"),
        )
        .arg(
            Arg::new("confirm")
                .long("confirm")
                .value_name("TOKEN")
                .help("Save the exact addition from an earlier preview"),
        )
        .arg(
            Arg::new("yes")
                .long("yes")
                .action(ArgAction::SetTrue)
                .conflicts_with("confirm")
                .help("Save the addition without asking"),
        )
}

pub(super) fn add_lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        input,
        mode,
        cancel,
        method,
        ..
    } = run;
    let record = match args.get_one::<String>("reference") {
        None if mode.stdin_terminal() => return Err(Failure::new(ErrorCode::Usage, cli("cli-add-what", &[]))),
        None if input.fill_buf().is_ok_and(<[u8]>::is_empty) => {
            return Err(Failure::new(ErrorCode::Usage, cli("cli-add-what", &[])));
        }
        None => {
            let value = stdin_json(input)?;
            if let Some(id) = args.get_one::<String>("choice") {
                #[derive(serde::Deserialize)]
                struct SavedLookup {
                    data: ibis_engine::online::LookupResult,
                }
                let saved: SavedLookup =
                    serde_json::from_value(value).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
                ibis_engine::online::catalogue_search::select(&saved.data, id)?.clone()
            } else {
                value
            }
        }
        Some(reference) => {
            let lookup = dispatch(engine, Method::Lookup, &json!({"identifier": reference}), cancel)?;
            let Response::Engine(Reply::Lookup(found)) = lookup.data else {
                return Err(EngineError::new(ErrorCode::Internal).into());
            };
            // A search never chooses a work to save, even with just one match.
            let Some(work) = found.found else {
                // The lookup explains how to use these exact choices. Catalogue
                // IDs cannot themselves be looked up as fresh identifiers.
                if let Some(instructions) = lookup.text {
                    return Err(Failure::new(ErrorCode::Usage, instructions));
                }
                let works = ibis_engine::online::offered(&found.choices);
                let message = if found.choices.iter().any(|choice| !choice.grants.is_empty()) {
                    "online-grant-choices"
                } else {
                    "cli-add-choose"
                };
                return Err(Failure::new(ErrorCode::Usage, cli(message, &[("works", &works)])));
            };
            work.record
        }
    };
    if args.get_flag("to-zotero") && !args.contains_id("library") {
        let open = engine.libraries().map_err(Failure::from)?.libraries;
        let groups: Vec<_> = open
            .iter()
            .filter(|info| info.zotero.is_some() || info.zotero_web.is_some())
            .collect();
        if !groups.is_empty() && !groups.iter().any(|info| info.is_own_zotero()) {
            let ids = groups
                .iter()
                .map(|info| human::field(info.id.as_str()))
                .collect::<Vec<_>>();
            return Err(Failure::new(
                ErrorCode::Usage,
                cli("cli-add-group", &[("ids", &ids.join(", "))]),
            ));
        }
    }
    let bib = chosen(args, "bib")?;
    let destination = bib.as_ref().map_or_else(
        || json!({"kind":"zotero", "library":args.get_one::<String>("library")}),
        |path| json!({"kind":"bibtex", "path":path}),
    );
    let mut params = json!({"record":record, "destination":destination,
    "pdf":chosen(args, "pdf")?, "confirm":args.get_one::<String>("confirm")});
    let add = |params: &Value| {
        dispatch(engine, method, params, cancel).map_err(|error| {
            use ibis_engine::write::WriteProblem;
            if matches!(
                error.refusal,
                Some(WriteProblem::Unreadable | WriteProblem::LibraryKind)
            ) && let Some(path) = &bib
                && let Some(reason) = human::path_reason(path)
            {
                return Failure::explained(error, human::unopened(path, &reason));
            }
            Failure::from(error)
        })
    };
    let mut result = add(&params)?;
    let json = matches.get_flag("json");
    if let Response::Engine(Reply::Added(ibis_engine::online::Added::Preview { preview })) = &result.data {
        let asked = !json && !args.get_flag("yes") && mode.stdin_terminal() && mode.stderr_terminal();
        let yes = args.get_flag("yes")
            || asked && {
                // Beside the question, so it is seen when the answer goes to a file.
                eprintln!("{}", terminal_display(&preview.contents));
                if let Some(pdf) = &preview.attachment {
                    eprintln!("PDF: {}", human::field(pdf));
                }
                let name = human::field(&preview.changes.file);
                agreed(input, &cli("cli-bib-ask", &[("name", &name)]))
            };
        if yes {
            params["confirm"] = json!(preview.changes.confirm);
            result = add(&params)?;
        } else if asked {
            result.text = Some(cli("cli-bib-not-written", &[]));
        }
    }
    if let (
        Some(text),
        Response::Engine(Reply::Added(
            ibis_engine::online::Added::Bibtex { undo, .. } | ibis_engine::online::Added::Zotero { undo, .. },
        )),
    ) = (&mut result.text, &result.data)
    {
        text.push('\n');
        text.push_str(&cli("cli-add-undo", &[("addition", undo.as_str())]));
    }
    Ok(Step::Done(Box::new(Execution::Result(result, None))))
}

pub(super) fn declare_undo_lookup(_: Method, subcommand: Command) -> Command {
    subcommand
        .arg(
            Arg::new("addition")
                .value_name("ADDITION")
                .required(true)
                .help("The addition to undo, as ibis add printed it"),
        )
        .arg(
            Arg::new("yes")
                .long("yes")
                .action(ArgAction::SetTrue)
                .help("Remove the addition without asking"),
        )
}

/// Asks on the terminal, and takes only a clear yes.
pub(super) fn agreed(input: &mut impl BufRead, question: &str) -> bool {
    eprint!("{question} ");
    let _ = std::io::Write::flush(&mut std::io::stderr());
    let mut answer = String::new();
    input.read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
}

pub(super) fn undo_lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        args,
        input,
        mode,
        matches,
        ..
    } = run;
    let addition = args.get_one::<String>("addition").map_or("", String::as_str);
    if !args.get_flag("yes") {
        let (_, settings) = crate::settings_backup::settings_file()?;
        let (title, name) = match ibis_engine::abilities::changes::undoes(&settings, addition) {
            Some((spots, documents)) => (human::field(&spots), human::field(&documents)),
            None => {
                let added = ibis_engine::write::Proposals::beside(&settings).get(addition)?;
                (human::field(added.title()), human::field(&added.target.place()))
            }
        };
        let what = [("title", title.as_str()), ("name", name.as_str())];
        if matches.get_flag("json") || !mode.stdin_terminal() || !mode.stderr_terminal() {
            return Err(Failure::new(ErrorCode::Usage, cli("cli-undo-say-yes", &what)));
        }
        if !agreed(input, &cli("cli-undo-ask", &what)) {
            eprintln!("{}", cli("cli-undo-kept", &[]));
            return Ok(Step::Done(Box::new(Execution::Stdio(
                ibis_core::contract::ExitCode::Ok,
            ))));
        }
    }
    Ok(Step::Ask(json!({"undo": addition})))
}
