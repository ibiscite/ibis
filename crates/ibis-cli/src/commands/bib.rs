use super::*;

pub(super) fn declare_bib(_: Method, subcommand: Command) -> Command {
    let yes = || {
        Arg::new("yes")
            .long("yes")
            .action(ArgAction::SetTrue)
            .help("Write the change without asking")
    };
    let file = |help: &'static str| {
        Arg::new("bib")
            .value_name("BIB_FILE")
            .required(true)
            .value_parser(clap::value_parser!(PathBuf))
            .help(help)
    };
    let keys_from = Arg::new("keys-from")
        .long("keys-from")
        .value_name("FILE")
        .value_parser(clap::value_parser!(PathBuf))
        .conflicts_with("document")
        .help("Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments");
    subcommand
    .about("Check or change a .bib file, with every change shown first and one exact undo")
    .subcommand_required(true)
    .arg_required_else_help(true)
    .after_help(
        "A change is shown as a diff first. At a terminal Ibis asks before writing; --yes writes\n\
         without asking. Each write prints a token for one exact undo. @comment groups (BibDesk,\n\
         JabRef), @string and @preamble blocks are kept byte for byte.\n\n\
         Examples:\n  \
         ibis bib check refs.bib\n  \
         ibis bib fix refs.bib --protect-capitals --sort\n  \
         ibis bib fix refs.bib --rename-files\n  \
         ibis bib fix refs.bib --free-pdfs\n  \
         ibis bib fix refs.bib --key-style author-year-word --document thesis.tex\n  \
         ibis bib fix refs.bib --dois --names\n  \
         ibis bib replace refs.bib --field journal --find '^J\\. ' --replace 'Journal of '\n  \
         ibis bib merge refs.bib colleague.bib --yes\n  \
         ibis bib add refs.bib lin2021lantern=lin-lanterns\n  \
         ibis bib export --document thesis.tex --file library.bib --to references.bib\n  \
         ibis bib undo refs.bib TOKEN",
    )
    .subcommand(
        Command::new("check")
            .about("Check a .bib file without changing it")
            .arg(file("The .bib file to check")),
    )
    .subcommand(
        Command::new("fix")
            .about("Tidy a .bib file: capitals, journal spellings, key style and order")
            .arg(file("The .bib file to change"))
            .arg(Arg::new("key-style").long("key-style").value_name("PATTERN")
                .value_parser(["author-year-word", "author-year-title", "author-title-year", "author-year", "author-colon-year"])
                .help("Rename keys that don’t follow PATTERN, such as author-year-word (vale2024paper)"))
            .arg(Arg::new("document").long("document").value_name("MANUSCRIPT").action(ArgAction::Append)
                .value_parser(clap::value_parser!(PathBuf))
                .help("With --key-style, report which renamed keys this manuscript cites"))
            .arg(Arg::new("journals").long("journals").action(ArgAction::SetTrue)
                .help("Give each journal the spelling the file uses most"))
            .arg(Arg::new("protect-capitals").long("protect-capitals").action(ArgAction::SetTrue)
                .help("Put capitals a style would lowercase in braces, such as {DNA}"))
            .arg(Arg::new("sort").long("sort").action(ArgAction::SetTrue).help("Sort entries by key"))
            .arg(Arg::new("rename-files").long("rename-files").action(ArgAction::SetTrue)
                .conflicts_with("key-style")
                .help("Rename attached files in the .bib file's folder after their references, such as Lee 2026 - Title.pdf"))
            .arg(Arg::new("free-pdfs").long("free-pdfs").action(ArgAction::SetTrue)
                .conflicts_with_all(["key-style", "rename-files"])
                .help("Save free PDFs Unpaywall finds for entries without a file beside the .bib, and attach them (online)"))
            .arg(Arg::new("missing-keys").long("missing-keys").action(ArgAction::SetTrue)
                .conflicts_with("key-style")
                .help("Give entries without a citation key one in the file's own pattern; until then no library has them"))
            .arg(Arg::new("dois").long("dois").action(ArgAction::SetTrue)
                .help("Tidy DOIs, and add ones Crossref finds by exact title and year (online)"))
            .arg(Arg::new("names").long("names").action(ArgAction::SetTrue)
                .help("Write authors' full given names where ORCID has them (online)"))
            .arg(yes()),
    )
    .subcommand(
        Command::new("replace")
            .about("Find and replace text in chosen fields")
            .arg(file("The .bib file to change"))
            .arg(Arg::new("find").long("find").value_name("REGEX").required(true).help("The regular expression to find"))
            .arg(Arg::new("replace").long("replace").value_name("TEXT").required(true).help("The replacement; $1 names a group"))
            .arg(Arg::new("field").long("field").value_name("FIELD").required(true).action(ArgAction::Append)
                .help("A field to change, such as journal; repeat for more"))
            .arg(yes()),
    )
    .subcommand(
        Command::new("merge")
            .about(cli("cli-merge-about", &[]))
            .arg(Arg::new("bib").value_name("BIB_FILE").required(true)
                .value_parser(clap::value_parser!(PathBuf)).help(cli("cli-merge-ours", &[])))
            .arg(Arg::new("other").value_name("OTHER_BIB").required(true).help(cli("cli-merge-theirs", &[])))
            .arg(Arg::new("take").long("take").value_name("LINE").action(ArgAction::Append)
                .help(cli("cli-merge-take", &[])))
            .arg(Arg::new("leave").long("leave").value_name("LINE").action(ArgAction::Append)
                .help(cli("cli-merge-leave", &[])))
            .arg(Arg::new("revision").long("revision").value_name("TOKEN").help(cli("cli-merge-revision", &[])))
            .arg(Arg::new("document").long("document").value_name("TEXT").action(ArgAction::Append)
                .value_parser(clap::value_parser!(PathBuf)).help(cli("cli-merge-document", &[])))
            .arg(Arg::new("change-text").long("change-text").action(ArgAction::SetTrue).requires("document")
                .help(cli("cli-merge-change-text", &[])))
            .arg(yes().help(cli("cli-merge-yes", &[]))),
    )
    .subcommand(
        Command::new("add")
            .about("Add library references under the keys a manuscript already cites")
            .after_help(
                "Each CITED=SOURCE writes the open libraries' reference SOURCE (its citation key) as a\n\
                 new entry under CITED, the key the manuscript uses, so the citation resolves without\n\
                 editing the manuscript. Existing entries are never changed; a key the file has is refused.\n\
                 ibis check suggests SOURCE for each missing key.\n\n\
                 Example:\n  \
                 ibis bib add refs.bib lin2021lantern=lin-lanterns",
            )
            .arg(file("The .bib file to add to"))
            .arg(
                Arg::new("entries")
                    .value_name("CITED=SOURCE")
                    .num_args(1..)
                    .required(true)
                    .help("The key the manuscript cites, = and the library reference's citation key"),
            )
            .arg(yes()),
    )
    .subcommand(
        Command::new("export")
            .about("Write a .bib of chosen references, for Overleaf's Git or Dropbox sync")
            .after_help(
                "References come from the open libraries by KEY, --keys-from, --document or --all, or from a\n\
                 .bib file with --from, keeping what a manuscript cites (--document).\n\
                 From open libraries, entries are sorted by citation key and keep the key the library\n\
                 gives them, so the same references always give the same file. Running again changes\n\
                 nothing, a changed file is replaced all at once, and only a file Ibis wrote and nobody changed is replaced.\n\
                 The file keeps its dialect, or follows the manuscript and selected libraries. Choose\n\
                 classic BibTeX with --bibtex or biblatex with --biblatex. Without --to, the entries are printed.\n\
                 While Zotero runs with Better BibTeX, Zotero references' entries come from Better BibTeX,\n\
                 with your Better BibTeX settings; --ibis-entries writes Ibis's own instead.\n\
                 From a file, the change is shown as a diff first and written with --yes, with one exact undo.\n\n\
                 Examples:\n  \
                 ibis bib export --document paper.tex --file library.bib --to ~/Overleaf/paper/refs.bib\n  \
                 ibis bib export vale2024lanterns fen2023clouds | pbcopy\n  \
                 ibis bib export --all --zotero --to ~/Documents/library.bib\n  \
                 ibis bib export --from library.bib --document thesis.tex --to references.bib --yes",
            )
            .arg(
                Arg::new("keys")
                    .value_name("KEY")
                    .num_args(1..)
                    .required_unless_present_any(["keys-from", "document", "all"])
                    .conflicts_with_all(["keys-from", "document", "from", "all"])
                    .help("Citation keys of the references"),
            )
            .arg(keys_from.conflicts_with_all(["from", "all"]))
            .arg(
                Arg::new("all")
                    .long("all")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["document", "from"])
                    .help("Every reference in the open libraries, as Settings › Libraries › Keep a .bib does"),
            )
            .arg(
                Arg::new("document")
                    .long("document")
                    .value_name("MANUSCRIPT")
                    .value_parser(clap::value_parser!(PathBuf))
                    .help("Use the references this manuscript cites"),
            )
            .arg(
                Arg::new("from")
                    .long("from")
                    .value_name("BIB_FILE")
                    .value_parser(clap::value_parser!(PathBuf))
                    .requires_all(["document", "to"])
                    .help("Take the references from this .bib file instead of the open libraries"),
            )
            .arg(
                Arg::new("to")
                    .long("to")
                    .value_name("PATH")
                    .value_parser(clap::value_parser!(PathBuf))
                    .help("Keep this .bib file, such as one in an Overleaf Git or Dropbox folder"),
            )
            .args(bib_dialect_args().map(|arg| arg.conflicts_with("from")))
            .arg(
                Arg::new("ibis-entries")
                    .long("ibis-entries")
                    .action(ArgAction::SetTrue)
                    .conflicts_with("from")
                    .help("Write Ibis's own entries even when Better BibTeX could write them"),
            )
            .arg(yes().requires("from")),
    )
    .subcommand(
        Command::new("undo")
            .about("Undo a write if the file is unchanged since")
            .arg(Arg::new("bib").value_name("FILE").required(true).value_parser(clap::value_parser!(PathBuf)).help(cli("cli-bib-undo-file", &[])))
            .arg(Arg::new("other").value_name("TOKEN").required_unless_present("keep-files").help("The token the write printed"))
            .arg(
                Arg::new("keep-files")
                    .long("keep-files")
                    .action(ArgAction::SetTrue)
                    .conflicts_with("other")
                    .help("End a merge that stopped halfway, and leave every file as it is"),
            ),
    )
}

pub(super) fn bib<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        names,
        input,
        mode,
        out,
        cancel,
        method,
        ..
    } = run;
    let (action, args) = args
        .subcommand()
        .map(|(action, args)| (if action == "export" { "extract" } else { action }, args))
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let path =
        chosen(args, if action == "extract" { "from" } else { "bib" })?.ok_or(EngineError::new(ErrorCode::Usage))?;
    let other = args.try_get_one::<String>("other").ok().flatten();
    let documents = args
        .try_get_many::<PathBuf>("document")
        .ok()
        .flatten()
        .into_iter()
        .flatten()
        .map(|path| real(path))
        .collect::<Result<Vec<_>, _>>()?;
    // Name the option a bib action is missing.
    let needs = |option: &str| {
        Failure::new(
            ErrorCode::Usage,
            cli("cli-bib-needs", &[("action", action), ("option", option)]),
        )
    };
    let mut params = json!({"action": action, "path": path});
    match action {
        "fix" => {
            params["keys"] = json!(args.get_one::<String>("key-style"));
            params["documents"] = json!(documents);
            params["journals"] = json!(args.get_flag("journals"));
            params["capitals"] = json!(args.get_flag("protect-capitals"));
            params["sort"] = json!(args.get_flag("sort"));
            params["files"] = json!(args.get_flag("rename-files"));
            params["pdfs"] = json!(args.get_flag("free-pdfs"));
            params["missing_keys"] = json!(args.get_flag("missing-keys"));
            params["set"] = json!(suggested_fixes(engine, &path, args, cancel)?);
        }
        "replace" => {
            params["find"] = json!(args.get_one::<String>("find").ok_or_else(|| needs("--find"))?);
            params["replace"] = json!(args.get_one::<String>("replace").ok_or_else(|| needs("--replace"))?);
            params["fields"] = json!(
                args.get_many::<String>("field")
                    .ok_or_else(|| needs("--field"))?
                    .collect::<Vec<_>>()
            );
        }
        "add" => {
            let entries = args
                .get_many::<String>("entries")
                .ok_or_else(|| needs("CITED=SOURCE"))?
                .map(|pair| {
                    let (key, source) = pair
                        .split_once('=')
                        .filter(|(key, source)| !key.trim().is_empty() && !source.trim().is_empty())?;
                    Some(json!({"key": key.trim(), "item": {"by": "key", "value": source.trim()}}))
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| needs("CITED=SOURCE"))?;
            params["entries"] = json!(entries);
        }
        "merge" => {
            params["documents"] = json!(documents);
            for option in ["take", "leave"] {
                params[option] = json!(
                    args.get_many::<String>(option)
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                );
            }
            params["change_text"] = json!(args.get_flag("change-text"));
            params["revision"] = json!(args.get_one::<String>("revision"));
            params["other"] = json!(real(Path::new(other.ok_or_else(|| needs("OTHER.bib"))?))?);
        }
        "extract" => {
            let [document] = documents.as_slice() else {
                return Err(needs("--document"));
            };
            params["document"] = json!(document);
            params["to"] = json!(chosen(args, "to")?.ok_or_else(|| needs("--to"))?);
        }
        "undo" if args.get_flag("keep-files") => params["action"] = json!("keep"),
        "undo" => params["token"] = json!(other.ok_or_else(|| needs("TOKEN"))?),
        _ => {}
    }
    let json = matches.get_flag("json");
    let explain = |error: EngineError| match error.reason {
        Some(ErrorReason::MissingFile) => Failure::explained(
            error,
            cli(
                "cli-file-unopened",
                &[
                    ("path", &human::field(&path.display().to_string())),
                    ("reason", &cli("cli-file-missing", &[])),
                ],
            ),
        ),
        // The engine's only other refusal of a replace is its pattern.
        None if action == "replace"
            && error.code == ErrorCode::BadInput
            && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) =>
        {
            Failure::explained(error, cli("cli-bib-pattern-invalid", &[]))
        }
        _ => error.into(),
    };
    let mut result = dispatch(engine, method, &params, cancel).map_err(explain)?;
    if let Response::Engine(Reply::Bib(bib)) = &result.data
        && let ibis_engine::write::bibtools::BibResult::Preview(change) = bib.as_ref()
        && change.has_changes()
    {
        let confirm = change.changes.confirm.clone();
        if let Some(review) = &change.review {
            params["revision"] = json!(review.revision);
        }
        let said_yes = args.try_get_one::<bool>("yes").ok().flatten().copied().unwrap_or(false);
        let asked = !json && !said_yes && mode.stdin_terminal() && mode.stderr_terminal();
        let yes = said_yes
            || asked && {
                // Show the change before asking about it.
                println!("{}", human::bib_preview(change, out));
                let ask = if change.changes_text() {
                    "cli-merge-ask"
                } else {
                    "cli-bib-ask"
                };
                eprint!("{} ", cli(ask, &[("name", &change.changes.file)]));
                let mut answer = String::new();
                let _ = std::io::Write::flush(&mut std::io::stderr());
                input.read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
            };
        if yes {
            params["apply"] = json!(confirm);
            result = dispatch(engine, method, &params, cancel).map_err(explain)?;
        } else if asked {
            result.text = Some(cli("cli-bib-not-written", &[]));
            return Ok(Step::Done(Box::new(Execution::Result(result, None))));
        }
    }
    Ok(Step::Done(Box::new(Execution::Result(
        human::with_summary(result, json, holdings(engine), names, out),
        None,
    ))))
}

pub(super) fn export_bib<R: BufRead>(run: Run<'_, R>) -> Result<Step, Failure> {
    let Run {
        engine,
        matches,
        args,
        input,
        cancel,
        method,
        ..
    } = run;
    let keys = match args.get_one::<PathBuf>("keys-from") {
        Some(path) if path == Path::new("-") => keys::read(input)?,
        Some(path) => keys::file(path)?,
        None => args
            .get_many::<String>("keys")
            .into_iter()
            .flatten()
            .map(|key| KeyItem::from(key.as_str()))
            .collect(),
    };
    let destination = args
        .get_one::<PathBuf>("to")
        .map(std::path::absolute)
        .transpose()
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable))?;
    let document = chosen(args, "document")
        .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations))?;
    let mut params = json!({"destination": destination, "dialect": bib_dialect(args)});
    if args.try_get_one::<bool>("ibis-entries").ok().flatten() == Some(&true) {
        params["exporter"] = json!("ibis");
    }
    if let Some(document) = document {
        params["document"] = json!(document);
    } else if args.get_flag("all") {
        params["library"] = json!(true);
    } else {
        params["items"] = json!(
            keys.iter()
                .map(|item| json!({"by":"key","value":item.key}))
                .collect::<Vec<_>>()
        );
    }
    let result = dispatch(engine, method, &params, cancel).map_err(|error| match error.reason {
        Some(ErrorReason::DestinationExists | ErrorReason::DestinationUnwritable) => Failure::from(error),
        _ => failed_citation_key(engine, matches, &keys, error),
    })?;
    let Response::Engine(Reply::ExportBib(export)) = &result.data else {
        return Err(EngineError::new(ErrorCode::Internal).into());
    };
    let mut notes = Vec::new();
    let labels = &export.value.left_out_labels;
    if !labels.is_empty() {
        notes.push(cli(
            "cli-export-bib-left-out",
            &[("keys", &human::field(&labels.join(", ")))],
        ));
    }
    let text = match &destination {
        Some(path) => {
            let shown = human::quoted(&path.display().to_string());
            if export.value.written {
                cli(
                    "cli-export-bib-written",
                    &[("count", &export.value.keys.len().to_string()), ("path", &shown)],
                )
            } else {
                cli("cli-export-bib-unchanged", &[("path", &shown)])
            }
        }
        None => export.value.bibtex.clone(),
    };
    let mut result = result;
    if !matches.get_flag("json") {
        result.text = Some(text);
    }
    Ok(Step::Done(Box::new(Execution::Noted(result, notes))))
}

/// `--bibtex` and `--biblatex`: the dialect a `.bib` is written in, when not the project's.
pub(crate) fn bib_dialect_args() -> [Arg; 2] {
    [
        Arg::new("bibtex")
            .long("bibtex")
            .action(ArgAction::SetTrue)
            .conflicts_with("biblatex")
            .help("Write classic BibTeX for natbib and pdfLaTeX, whatever the project uses"),
        Arg::new("biblatex")
            .long("biblatex")
            .action(ArgAction::SetTrue)
            .help("Write biblatex fields and Unicode for Biber, whatever the project uses"),
    ]
}

pub(crate) fn bib_dialect(args: &clap::ArgMatches) -> Option<&'static str> {
    let set = |id| args.try_get_one::<bool>(id).ok().flatten().copied().unwrap_or(false);
    if set("biblatex") {
        Some("biblatex")
    } else if set("bibtex") {
        Some("bibtex")
    } else {
        None
    }
}
