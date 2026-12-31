use super::*;

pub(super) fn declare_lookup(method: Method, subcommand: Command) -> Command {
    let flag = flags(method);
    let prefixes = ibis_engine::online::catalogue_search::SOURCES
        .map(|s| format!("{}:", s.id()))
        .join(", ");
    subcommand
    .group(clap::ArgGroup::new("lookup-input").args(["identifier", "pdf"]).required(true))
    .arg(Arg::new("identifier").value_name("REFERENCE").help(format!("An identifier, grant:NUMBER (optionally followed by funder:10.13039/ID), software (pypi:NAME, cran:NAME, npm:NAME, github:OWNER/REPO, a Zenodo record or a CITATION.cff path), public URL, legal citation, BibTeX, RIS or CSL JSON, a reference copied from a reference list, title, search phrase or catalogue search ({prefixes})")))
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
    // A person without a library starts with this command, so it may make the file.
    let create = args.get_one::<PathBuf>("bib").is_some_and(|path| {
        path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
            && path
                .symlink_metadata()
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            && std::path::absolute(path).is_ok_and(|path| path.parent().is_some_and(Path::is_dir))
    });
    let bib = match create {
        true => destination(args, "bib")?,
        false => chosen(args, "bib")?,
    };
    let destination = bib.as_ref().map_or_else(
        || json!({"kind":"zotero", "library":args.get_one::<String>("library")}),
        |path| json!({"kind":"bibtex", "path":path}),
    );
    let mut params = json!({"record":record, "destination":destination,
    "pdf":chosen(args, "pdf")?, "confirm":args.get_one::<String>("confirm"), "create":create});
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
    let said_yes = args.get_flag("yes");
    let asks = !json && !said_yes && mode.stdin_terminal() && mode.stderr_terminal();
    let mut tries = 0;
    // Another program can save the file after the preview, and then there is a new one: show that too.
    while let Response::Engine(Reply::Added(ibis_engine::online::Added::Preview { preview })) = &result.data
        && (said_yes || asks)
    {
        if tries == 20 {
            return Err(EngineError::from(ibis_engine::write::WriteError::from(
                ibis_engine::write::WriteProblem::Changed,
            ))
            .into());
        }
        tries += 1;
        if asks {
            // Beside the question, so it is seen when the answer goes to a file.
            eprintln!("{}", terminal_display(&preview.contents));
            if let Some(pdf) = &preview.attachment {
                eprintln!("PDF: {}", human::field(pdf));
            }
            for line in [&preview.creates, &preview.sends].into_iter().flatten() {
                eprintln!("{line}");
            }
            let name = human::field(&preview.changes.file);
            if !agreed(input, &cli("cli-bib-ask", &[("name", &name)])) {
                result.text = Some(cli("cli-bib-not-written", &[]));
                break;
            }
        }
        if bib.is_none() && preview.attachment.is_some() && mode.stderr_terminal() {
            eprintln!("{}", cli("cli-add-sending-pdf", &[]));
        }
        params["confirm"] = json!(preview.changes.confirm);
        result = add(&params)?;
    }
    if let (
        Some(text),
        Response::Engine(Reply::Added(
            ibis_engine::online::Added::Bibtex { undo: Some(undo), .. }
            | ibis_engine::online::Added::Zotero { undo: Some(undo), .. },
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
                .help("The change to undo, as Ibis printed it. Without it, Ibis shows the last change and asks"),
        )
        .arg(
            Arg::new("yes")
                .long("yes")
                .action(ArgAction::SetTrue)
                .help("Undo the change without asking"),
        )
}

/// Asks on the terminal, and takes only a clear yes.
pub(super) fn agreed(input: &mut impl BufRead, question: &str) -> bool {
    eprint!("{question} ");
    let _ = std::io::Write::flush(&mut std::io::stderr());
    let mut answer = String::new();
    input.read_line(&mut answer).is_ok() && matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

pub(super) fn undo_lookup<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        args,
        input,
        mode,
        matches,
        ..
    } = run;
    let named = args.get_one::<String>("addition").cloned();
    // Only a change that was named, or shown and agreed to, is taken back.
    let last = named.is_none();
    let (_, settings) = crate::settings_backup::settings_file()?;
    let addition = named
        .or_else(|| ibis_engine::abilities::changes::newest(&settings))
        .unwrap_or_default();
    if last || !args.get_flag("yes") {
        let (title, name) = ibis_engine::abilities::changes::undoes(&settings, &addition)
            .map(|(spots, documents)| (human::field(&spots), human::field(&documents)))
            .ok_or_else(|| {
                let gone = ibis_engine::write::WriteError::from(ibis_engine::write::WriteProblem::NothingToUndo);
                match last {
                    true => Failure::explained(gone.into(), cli("picker-native-nothing-to-undo", &[])),
                    false => gone.into(),
                }
            })?;
        let what = [
            ("title", title.as_str()),
            ("name", name.as_str()),
            ("addition", addition.as_str()),
        ];
        if args.get_flag("yes") || matches.get_flag("json") || !mode.stdin_terminal() || !mode.stderr_terminal() {
            let message = if last { "cli-undo-last" } else { "cli-undo-say-yes" };
            return Err(Failure::new(ErrorCode::Usage, cli(message, &what)));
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
